"""The test phone over wireless adb: connect, install the built APK, start the app, pull recordings.

    & $py .claude/skills/apk/scripts/phone.py connect          # find the phone (mdns), connect
    & $py .claude/skills/apk/scripts/phone.py install          # install app-debug.apk, start the app
    & $py .claude/skills/apk/scripts/phone.py pull out/live/phone   # the app's saved recordings

Wireless debugging is paired once on the phone; its port changes, so `connect` looks it up
with `adb mdns services` (the `_adb-tls-connect` entry) each time. Nothing about the phone
(address, name) is written anywhere: it is only printed.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
ADB = Path(os.environ["LOCALAPPDATA"]) / "Android" / "Sdk" / "platform-tools" / "adb.exe"
APK = ROOT / "apps" / "app" / "build" / "outputs" / "apk" / "debug" / "app-debug.apk"
PACKAGE = "org.phonon.app.dev"   # the debug build ("Phonon dev"); a release is org.phonon.app
ACTIVITY = f"{PACKAGE}/org.phonon.app.NewUiActivity"   # the class keeps the code's package
RECORDINGS = f"/sdcard/Android/data/{PACKAGE}/files/recordings"


def adb(*args: str) -> str:
    p = subprocess.run([str(ADB), *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if p.returncode != 0:
        raise RuntimeError(f"adb {' '.join(args)}: {(p.stderr or p.stdout).strip()}")
    return p.stdout


def connected() -> list[str]:
    return [l.split()[0] for l in adb("devices").split("\n")[1:] if l.strip().endswith("device")]


def connect() -> int:
    if connected():
        print("phone connected")
        return 0
    found = re.findall(r"_adb-tls-connect\._tcp\.?\s+(\d+\.\d+\.\d+\.\d+:\d+)", adb("mdns", "services"))
    for addr in found:
        adb("connect", addr)
        if connected():
            print("phone connected")
            return 0
    print("phone not found: on the phone, Developer options -> Wireless debugging must be ON "
          "(it switches itself off after a reboot or a Wi-Fi change); the PC and the phone on one Wi-Fi")
    return 1


def install() -> int:
    if not APK.exists():
        print(f"no APK: build it first (from apps/: .\\gradlew.bat assembleDebug)")
        return 2
    if connect() != 0:
        return 1
    print(adb("install", "-r", str(APK)).strip().split("\n")[-1])     # "Success"
    adb("shell", "am", "start", "-n", ACTIVITY)
    print("app started")
    return 0


def pull(dest: str) -> int:
    if connect() != 0:
        return 1
    d = ROOT / dest
    d.mkdir(parents=True, exist_ok=True)
    print(adb("pull", RECORDINGS, str(d)).strip().split("\n")[-1])
    return 0


def main() -> int:
    if len(sys.argv) < 2 or sys.argv[1] not in ("connect", "install", "pull"):
        print(__doc__)
        return 2
    if not ADB.exists():
        print(f"adb not found at {ADB} (Android SDK platform-tools)")
        return 2
    try:
        if sys.argv[1] == "connect":
            return connect()
        if sys.argv[1] == "install":
            return install()
        return pull(sys.argv[2] if len(sys.argv) > 2 else "out/live/phone")
    except RuntimeError as e:
        print(e)
        return 1


if __name__ == "__main__":
    sys.exit(main())
