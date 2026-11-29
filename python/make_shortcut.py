"""Create the Phonon shortcuts (Desktop and Start menu) on Windows.

    python make_shortcut.py

Two apps, as on the phone until the new UI reaches parity:

- "Phonon (new UI)": the PC app on the shared Compose UI (android/desktop, no Python).
  Build it first, from android/:  .\\gradlew.bat :desktop:createDistributable
  This script copies the built app (Phonon.exe + its own Java runtime, ~120 MB) to
  %LOCALAPPDATA%\\Programs\\Phonon (outside OneDrive, like an installed program) and
  points the shortcut at it. Run the script again after each rebuild to update it
  (close the app first: Windows cannot replace files of a running program).
- "Phonon": the older PySide GUI, desktop.py, run by the venv's pythonw.exe (no console).

The paths are taken from where this script and the running Python are, so nothing
personal is stored in the project.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
BUILT = HERE.parent / "android" / "desktop" / "build" / "compose" / "binaries" / "main" / "app" / "Phonon"
ICON = HERE / "phonon_gui" / "icon.ico"


def shortcut(name: str, target: Path, args: str, workdir: Path, icon: Path) -> str:
    """A .lnk on the Desktop and in the Start menu. WScript.Shell is Windows' built-in COM
    object for shortcuts; PowerShell creates it without any extra Python package."""
    ps = f"""
$sh = New-Object -ComObject WScript.Shell
foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {{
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
            print(f"ERROR: cannot replace {dest}: close Phonon (new UI) and run this again")
            return 3
        shutil.copytree(BUILT, dest)
        shutil.rmtree(old, ignore_errors=True)
        made.append(shortcut("Phonon (new UI)", dest / "Phonon.exe", "", dest, ICON))
    else:
        print("Phonon (new UI) not built yet: from android/ run  .\\gradlew.bat :desktop:createDistributable")
    # the older PySide GUI
    pythonw = Path(sys.executable).with_name("pythonw.exe")
    if pythonw.exists():
        made.append(shortcut("Phonon", pythonw, f'"{HERE / "desktop.py"}"', HERE, ICON))
    else:
        print(f"Phonon (PySide GUI) skipped: {pythonw} not found (run this with the venv's python.exe)")
    if made:
        print("Created / updated:\n  " + "\n  ".join(made))
    return 0 if made else 2


if __name__ == "__main__":
    sys.exit(main())
