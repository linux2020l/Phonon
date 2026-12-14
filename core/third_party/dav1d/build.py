"""Build dav1d (the AV1 decoder, BSD-2) with Phonon's keep-partial patch, as static libraries
for the core (DECISIONS E8, README.md here).

    & $py core/third_party/dav1d/build.py                # PC + both Android ABIs, ~3 min
    & $py core/third_party/dav1d/build.py --target x86_64-pc-windows-msvc

Output: <dav1d dir>/<rust target>/{include,lib/libdav1d.a}, where <dav1d dir> is
%CARGO_TARGET_DIR%/dav1d (outside the repository, like every build output). phonon-core's
build.rs links from there and says to run this script when a library is missing.

What it does, per target: fetch the tagged source once (its commit is checked), apply
keep-partial.patch (a patch that no longer applies stops the build: port it, see README),
then meson + ninja (installed by pip into a venv in <dav1d dir>, not into the project's).
Needs git; for Windows the MSVC Build Tools (found by vswhere); for Android the NDK (the
newest in the Android SDK, or ANDROID_NDK_HOME).

The library is built without assembly (pure C: no nasm, the same code everywhere) and with
8-bit only (Phonon sends 8-bit pictures): smaller, and decoding a strip takes milliseconds.
"""
import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

VERSION = "1.5.1"
COMMIT = "42b2b24fb8819f1ed3643aa9cf2a62f03868e3aa"  # the tag's commit, checked after the clone
URL = "https://code.videolan.org/videolan/dav1d.git"
HERE = Path(__file__).resolve().parent
PATCH = HERE / "keep-partial.patch"
# pinned so that a rebuild gives the same library
PIP_TOOLS = ["meson==1.12.1", "ninja==1.13.2"]
ANDROID_API = 24  # the app's minSdk
TARGETS = {
    # rust target triple: (kind, meson cpu_family)
    "x86_64-pc-windows-msvc": ("msvc", None),
    "aarch64-linux-android": ("android", "aarch64"),
    "x86_64-linux-android": ("android", "x86_64"),
}
MESON_OPTIONS = ["--buildtype=release", "--default-library=static", "-Denable_asm=false",
                 "-Denable_tools=false", "-Denable_tests=false", "-Denable_examples=false",
                 "-Dbitdepths=8", "-Dlogging=false"]


def run(cmd, **kw):
    print("  $", " ".join(str(c) for c in cmd) if isinstance(cmd, list) else cmd, flush=True)
    subprocess.run(cmd, check=True, **kw)


def default_dir() -> Path:
    target_dir = os.environ.get("CARGO_TARGET_DIR")
    if not target_dir:
        sys.exit("CARGO_TARGET_DIR is not set (docs/COMMANDS.md 1: build output stays outside "
                 "the repository); or give --out")
    return Path(target_dir) / "dav1d"


def source(out: Path) -> Path:
    """The patched source tree, made once (a marker file says it is complete)."""
    src = out / f"src-{VERSION}"
    marker = src / ".phonon-patched"
    if marker.exists() and marker.read_text() == PATCH.read_text(encoding="utf-8"):
        return src
    if src.exists():
        shutil.rmtree(src)
    # LF line endings whatever the user's git does, so the patch applies on Windows too
    run(["git", "-c", "core.autocrlf=false", "-c", "advice.detachedHead=false", "clone", "-q",
         "--depth", "1", "--branch", VERSION, URL, str(src)])
    head = subprocess.run(["git", "-C", str(src), "rev-parse", "HEAD"], check=True,
                          capture_output=True, text=True).stdout.strip()
    if head != COMMIT:
        sys.exit(f"dav1d {VERSION}: got commit {head}, expected {COMMIT} (the tag moved?)")
    check = subprocess.run(["git", "-C", str(src), "apply", "--check", str(PATCH)],
                           capture_output=True, text=True)
    if check.returncode:
        sys.exit("keep-partial.patch does not apply to dav1d " + VERSION + ":\n" + check.stderr
                 + "\nPort the patch (core/third_party/dav1d/README.md), never build without it.")
    run(["git", "-C", str(src), "apply", str(PATCH)])
    marker.write_text(PATCH.read_text(encoding="utf-8"))
    return src


def tools(out: Path) -> Path:
    """A venv with meson + ninja; returns its scripts folder."""
    venv = out / "venv"
    scripts = venv / ("Scripts" if os.name == "nt" else "bin")
    if not (scripts / ("meson.exe" if os.name == "nt" else "meson")).exists():
        run([sys.executable, "-m", "venv", str(venv)])
        run([str(scripts / "python"), "-m", "pip", "install", "-q", *PIP_TOOLS])
    return scripts


def vcvars() -> str:
    vswhere = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / \
        "Microsoft Visual Studio/Installer/vswhere.exe"
    if not vswhere.exists():
        sys.exit("vswhere not found: install the Visual Studio Build Tools (C++ workload)")
    vs = subprocess.run([str(vswhere), "-products", "*", "-latest", "-requires",
                         "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property",
                         "installationPath"], check=True, capture_output=True, text=True).stdout.strip()
    bat = Path(vs) / "VC/Auxiliary/Build/vcvars64.bat"
    if not vs or not bat.exists():
        sys.exit("MSVC not found: install the Visual Studio Build Tools (C++ workload)")
    return str(bat)


def ndk() -> Path:
    home = os.environ.get("ANDROID_NDK_HOME")
    if home:
        return Path(home)
    sdk = Path(os.environ.get("ANDROID_HOME") or Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk")
    versions = sorted((sdk / "ndk").glob("*"), key=lambda p: [int(x) for x in p.name.split(".")])
    if not versions:
        sys.exit(f"no NDK in {sdk / 'ndk'} (docs/COMMANDS.md 1)")
    return versions[-1]


def cross_file(out: Path, target: str, cpu: str) -> Path:
    host = {"nt": "windows-x86_64"}.get(os.name, "linux-x86_64")
    bin_ = (ndk() / "toolchains/llvm/prebuilt" / host / "bin").as_posix()
    ext = ".cmd" if os.name == "nt" else ""
    triple = {"aarch64": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}[cpu]
    f = out / f"cross-{target}.txt"
    f.write_text(f"""[binaries]
c = '{bin_}/{triple}{ANDROID_API}-clang{ext}'
ar = '{bin_}/llvm-ar{'.exe' if os.name == 'nt' else ''}'
strip = '{bin_}/llvm-strip{'.exe' if os.name == 'nt' else ''}'
[host_machine]
system = 'android'
cpu_family = '{cpu}'
cpu = '{cpu}'
endian = 'little'
""")
    return f


def build(out: Path, src: Path, scripts: Path, target: str):
    kind, cpu = TARGETS[target]
    prefix = out / target
    work = out / f"build-{target}"
    if work.exists():
        shutil.rmtree(work)
    if prefix.exists():
        shutil.rmtree(prefix)
    meson, ninja = scripts / "meson", scripts / "ninja"
    # prefix "/" + destdir: a cross build for Android does not take a Windows path as its
    # prefix (not absolute for the target); the files land in <prefix dir>/{include,lib}
    setup = [str(meson), "setup", str(work), str(src), "--prefix=/", "--libdir=lib", *MESON_OPTIONS]
    install = [str(meson), "install", "-C", str(work), "--quiet", "--destdir", str(prefix)]
    if kind == "msvc":
        # the dynamic C runtime, as Rust's MSVC target links; vcvars puts cl.exe on PATH for
        # this one cmd only (each step is chained in it: %PATH% would be expanded too early)
        setup.append("-Db_vscrt=md")
        line = " && ".join(subprocess.list2cmdline(c) for c in [setup, [str(ninja), "-C", str(work)], install])
        run(f'call "{vcvars()}" >nul && {line}', shell=True)
    else:
        # the cross file beside the build folder: meson wants that folder empty
        setup += ["--cross-file", str(cross_file(out, target, cpu))]
        env = dict(os.environ, PATH=str(scripts) + os.pathsep + os.environ["PATH"])
        run(setup, env=env)
        run([str(ninja), "-C", str(work)], env=env)
        run(install, env=env)
    lib = prefix / "lib" / "libdav1d.a"
    if not lib.exists():
        sys.exit(f"{lib} was not built")
    shutil.rmtree(work)
    print(f"  -> {lib} ({lib.stat().st_size // 1024} kB)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--target", action="append", choices=sorted(TARGETS),
                    help="a Rust target (repeatable); default: all")
    ap.add_argument("--out", type=Path, help="default: %%CARGO_TARGET_DIR%%/dav1d")
    a = ap.parse_args()
    out = (a.out or default_dir()).resolve()
    out.mkdir(parents=True, exist_ok=True)
    src = source(out)
    scripts = tools(out)
    for target in a.target or [t for t in TARGETS if os.name == "nt" or TARGETS[t][0] != "msvc"]:
        print(f"dav1d {VERSION} + keep-partial for {target}", flush=True)
        build(out, src, scripts, target)


if __name__ == "__main__":
    main()
