---
name: pc-app
description: Rebuild the Phonon PC app and install it where the author's "Phonon" shortcut points (%LOCALAPPDATA%\Programs\Phonon). Use it after every change that the PC app shows (apps/shared, apps/desktop, the core through phonon-api / phonon-jni) once the checks are green, so the author's installed app is the new one, and when the author says "rebuild the PC app", "update the app on the PC", "встанови нову версію".
---

# pc-app

From `apps/`, in PowerShell (~2 min; say so before starting):

```powershell
.\gradlew.bat :desktop:createDistributable --console=plain
& $py ../python/tools/make_shortcut.py
```

`createDistributable` builds the app with its own Java runtime and the core's DLL;
`make_shortcut.py` copies it to `%LOCALAPPDATA%\Programs\Phonon` (outside OneDrive) and
updates the "Phonon" shortcut on the Desktop and in the Start menu.

Exit codes of `make_shortcut.py`:
- 0: installed; tell the author it is the new version.
- 3: the app is running (Windows cannot replace a running program's files). Nothing was
  changed: ask the author to close Phonon, then run the script again (no rebuild needed).
- 2: nothing built: the Gradle step failed; read its output.

To look at a UI change yourself after installing, the `run` skill can start the app and take
a screenshot; say what you looked at and what you saw.
