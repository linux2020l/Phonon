"""Create "Image Over Sound" shortcuts (Desktop and Start menu) for desktop.py.

    python make_shortcut.py

Windows only. The shortcut runs the venv's pythonw.exe (no console window) on
desktop.py, in this folder, with imgsound_gui/icon.ico. The paths are taken
from where this script and the running Python are, so nothing personal is
stored in the project. Run it again after moving the project or the venv.
"""

import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAME = "Image Over Sound"


def main() -> int:
    if sys.platform != "win32":
        print("Windows only")
        return 1
    pythonw = Path(sys.executable).with_name("pythonw.exe")
    if not pythonw.exists():
        print(f"ERROR: {pythonw} not found (run this with the venv's python.exe)")
        return 2
    icon = HERE / "imgsound_gui" / "icon.ico"
    # WScript.Shell is Windows' built-in COM object for .lnk files; PowerShell
    # can create it without any extra Python package.
    ps = f"""
$sh = New-Object -ComObject WScript.Shell
foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {{
    $lnk = $sh.CreateShortcut((Join-Path $dir '{NAME}.lnk'))
    $lnk.TargetPath = '{pythonw}'
    $lnk.Arguments = '"{HERE / "desktop.py"}"'
    $lnk.WorkingDirectory = '{HERE}'
    $lnk.IconLocation = '{icon},0'
    $lnk.Description = 'Image Over Sound: send pictures over audio'
    $lnk.Save()
    Write-Output (Join-Path $dir '{NAME}.lnk')
}}
"""
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ps],
                         capture_output=True, text=True)
    if out.returncode != 0:
        print(out.stderr)
        return out.returncode
    print("Created:\n  " + "\n  ".join(l for l in out.stdout.splitlines() if l.strip()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
