"""Create the Phonon shortcuts (Desktop and Start menu) on Windows.

    python tools/make_shortcut.py          # a release build -> "Phonon"
    python tools/make_shortcut.py --dev    # a test build (gradle -Pdev) -> "Phonon dev"
    python tools/make_shortcut.py --exp    # an experiment (gradle -Pexp) -> "Phonon exp"

"Phonon dev" lives beside "Phonon", as on the phone: %LOCALAPPDATA%\\Programs\\Phonon dev,
its own shortcut, data (~/Phonon dev) and keys (~/.phonon-dev), no automatic update check.
The script reads the built app's launcher settings and refuses to put a dev build in the
release's place or the other way round.

"Phonon": the PC app on the shared Compose UI (apps/desktop, no Python).
Build it first, from apps/:  .\\gradlew.bat :desktop:createDistributable
This script copies the built app (Phonon.exe + its own Java runtime, ~120 MB) to
%LOCALAPPDATA%\\Programs\\Phonon (outside OneDrive, like an installed program) and
points the shortcut at it. Run the script again after each rebuild to update it
(close the app first: Windows cannot replace files of a running program).
There is one UI now (DECISIONS I4, I5), so the shortcut is plain "Phonon": an old "Phonon"
shortcut (the removed PySide GUI) is overwritten, and the earlier "Phonon (new UI)" one,
made by this script before, is deleted.

The paths are taken from where this script and the running Python are, so nothing
personal is stored in the project.
"""

import argparse
import os
import shutil
import stat
import subprocess
import sys
from pathlib import Path

from phonon import ROOT

BUILT = ROOT / "apps" / "desktop" / "build" / "compose" / "binaries" / "main" / "app" / "Phonon"
ICON = ROOT / "apps" / "desktop" / "icon.ico"   # docs/design/icon/make_icons.py


def shortcut(name: str, target: Path, args: str, workdir: Path, icon: Path, replaces: str = "") -> str:
    """A .lnk on the Desktop and in the Start menu. WScript.Shell is Windows' built-in COM
    object for shortcuts; PowerShell creates it without any extra Python package.
    `replaces`: an older name of this shortcut, deleted from both places."""
    ps = f"""
$sh = New-Object -ComObject WScript.Shell
foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {{
    if ('{replaces}' -ne '') {{ Remove-Item -LiteralPath (Join-Path $dir '{replaces}.lnk') -ErrorAction SilentlyContinue }}
    $lnk = $sh.CreateShortcut((Join-Path $dir '{name}.lnk'))
    $lnk.TargetPath = '{target}'
    $lnk.Arguments = '{args}'
    $lnk.WorkingDirectory = '{workdir}'
    $lnk.IconLocation = '{icon},0'
    $lnk.Description = 'Phonon: pictures, files, text and voice as sound'
    $lnk.Save()
    Write-Output (Join-Path $dir '{name}.lnk')
}}
"""
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True)
    if out.returncode != 0:
        raise RuntimeError(out.stderr)
    return "\n  ".join(l for l in out.stdout.splitlines() if l.strip())


def build_kind(app: Path) -> str:
    """Which build the app is, by its launcher settings (app/Phonon.cfg, written by Compose's
    createDistributable): "dev" (-Dphonon.dev=true, gradle -Pdev), "exp" (gradle -Pexp) or "" (the release)."""
    cfg = app / "app" / "Phonon.cfg"
    text = cfg.read_text(encoding="utf-8", errors="replace") if cfg.exists() else ""
    return "exp" if "-Dphonon.dev=exp" in text else "dev" if "-Dphonon.dev=true" in text else ""


def remove_tree(path: Path) -> bool:
    """Delete a folder; True when it is gone. Windows refuses to delete a read-only file
    (the jpackage launcher Phonon.exe is one), so such a file is made writable and retried;
    anything still failing (a running app holds the file) is reported, not hidden."""
    def writable_retry(func, p, _exc):
        os.chmod(p, stat.S_IWRITE)
        func(p)
    try:
        shutil.rmtree(path, onexc=writable_retry) if sys.version_info >= (3, 12) \
            else shutil.rmtree(path, onerror=writable_retry)
        return True
    except OSError as e:
        print(f"WARNING: cannot delete {path}: {e}")
        return False


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    g = ap.add_mutually_exclusive_group()
    g.add_argument("--dev", action="store_true", help='install a test build (gradle -Pdev) as "Phonon dev"')
    g.add_argument("--exp", action="store_true", help='install an experiment (gradle -Pexp) as "Phonon exp"')
    args = ap.parse_args()
    if sys.platform != "win32":
        print("Windows only")
        return 1
    kind = "dev" if args.dev else "exp" if args.exp else ""
    name = f"Phonon {kind}".strip()
    made = []
    # the new PC app: copy the built app image where installed programs live
    if (BUILT / "Phonon.exe").exists():
        if (built := build_kind(BUILT)) != kind:
            flag = lambda k, dash: f"{dash}{k}" if k else f"no {dash}dev / {dash}exp"
            print(f"ERROR: the built app is made with {flag(built, '-P')}; it is not installed as \"{name}\". "
                  f"Build with {flag(kind, '-P')}, or run this with {flag(built, '--')}.")
            return 2
        dest = Path(os.environ["LOCALAPPDATA"]) / "Programs" / name
        # the old copy is renamed aside first: a rename fails whole (nothing touched) while
        # the app runs, where deleting file by file would leave a half-removed app
        for old in dest.parent.glob(f"{name}.old*"):    # leftovers of earlier updates
            remove_tree(old)
        n = 0
        while (old := dest.with_name(f"{name}.old{n or ''}")).exists():
            n += 1                                      # a leftover still locked: another name
        try:
            if dest.exists():
                dest.rename(old)
        except OSError:
            print(f"ERROR: cannot replace {dest}: close {name} and run this again")
            return 3
        shutil.copytree(BUILT, dest)
        if old.exists():
            remove_tree(old)
        made.append(shortcut(name, dest / "Phonon.exe", "", dest, ICON,
                             replaces="" if kind else "Phonon (new UI)"))
    else:
        print("Phonon not built yet: from apps/ run  .\\gradlew.bat :desktop:createDistributable"
              + (" -Pdev" if args.dev else ""))
    if made:
        print("Created / updated:\n  " + "\n  ".join(made))
    return 0 if made else 2


if __name__ == "__main__":
    sys.exit(main())
