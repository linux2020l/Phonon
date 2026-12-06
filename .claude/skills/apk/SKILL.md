---
name: apk
description: Build the Phonon Android APK, install it on the author's test phone over wireless adb, start the app, and pull the phone's recordings. Only when the author asks for it (/apk): the phone must be at hand.
disable-model-invocation: true
---

# apk

The author's rule (CLAUDE.local.md): build the APK only when they ask; they must have the phone
with them. That is why only the author starts this skill.

## 1. Build (~5 min: cargo-ndk builds the core for two ABIs; say so first)

From `apps/`, in PowerShell:

```powershell
.\gradlew.bat assembleDebug --console=plain
```

Result: `apps/app/build/outputs/apk/debug/app-debug.apk`.

## 2. Install and start

```powershell
& $py ../.claude/skills/apk/scripts/phone.py install
```

It finds the phone (wireless adb; the port changes, so it is looked up each time), installs
with `-r` (keeps the app's data: settings, keys, received files) and starts the app.
If the phone is not found, the script says why: usually Wireless debugging switched itself
off on the phone (after a reboot or a Wi-Fi change); the author turns it on again.

## 3. Check on the phone

Tell the author what to look at for the change that was built (the screen, the setting, the
behaviour), one short list. To read the screen yourself:

```powershell
& $env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe shell uiautomator dump /sdcard/ui.xml
& $env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe shell cat /sdcard/ui.xml
```

## 4. Recordings from the phone

The app saves what it heard when Settings -> "Save the audio heard" is on:

```powershell
& $py ../.claude/skills/apk/scripts/phone.py pull out/live/phone
```

After analysis, file each recording into `out/hwtest/runN/` (HARDWARE_TESTS.md has the
layout). A problem found on the phone is checked on the PC too (RULES 3).
