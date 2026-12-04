"""Create the Phonon shortcuts (Desktop and Start menu) on Windows.

    python tools/make_shortcut.py

"Phonon": the PC app on the shared Compose UI (android/desktop, no Python).
Build it first, from android/:  .\\gradlew.bat :desktop:createDistributable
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

import os
import shutil
import subprocess
import sys
from pathlib import Path

from phonon import ROOT

BUILT = ROOT / "android" / "desktop" / "build" / "compose" / "binaries" / "main" / "app" / "Phonon"
ICON = ROOT / "android" / "desktop" / "icon.ico"   # docs/design/icon/make_icons.py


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


def main() -> int:
    if sys.platform != "win32":
        print("Windows only")
        return 1
    made = []
    # the new PC app: copy the built app image where installed programs live
    if (BUILT / "Phonon.exe").exists():
        dest = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Phonon"
        # the old copy is renamed aside first: a rename fails whole (nothing touched) while
        # the app runs, where deleting file by file would leave a half-removed app
        for old in dest.parent.glob("Phonon.old*"):     # leftovers of earlier updates
            shutil.rmtree(old, ignore_errors=True)
        n = 0
        while (old := dest.with_name(f"Phonon.old{n or ''}")).exists():
            n += 1                                      # a leftover still locked: another name
        try:
            if dest.exists():
                dest.rename(old)
        except OSError:
            print(f"ERROR: cannot replace {dest}: close Phonon and run this again")
            return 3
        shutil.copytree(BUILT, dest)
        shutil.rmtree(old, ignore_errors=True)
        made.append(shortcut("Phonon", dest / "Phonon.exe", "", dest, ICON, replaces="Phonon (new UI)"))
    else:
        print("Phonon not built yet: from android/ run  .\\gradlew.bat :desktop:createDistributable")
    if made:
        print("Created / updated:\n  " + "\n  ".join(made))
    return 0 if made else 2


if __name__ == "__main__":
    sys.exit(main())
