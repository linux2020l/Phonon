---
name: pc-app
description: Rebuild the Phonon PC app as the test build "Phonon dev" and install it beside the release (%LOCALAPPDATA%\Programs\Phonon dev, its own shortcut, data and keys; the release "Phonon" is never touched). Use it after every change that the PC app shows (apps/shared, apps/desktop, the core through phonon-api / phonon-jni) once the checks are green, so the author's installed app is the new one, and when the author says "rebuild the PC app", "update the app on the PC", "встанови нову версію".
---

# pc-app

From `apps/`, in PowerShell (~2 min; say so before starting):

```powershell
.\gradlew.bat :desktop:createDistributable -Pdev --console=plain
& $py ../python/tools/make_shortcut.py --dev
```

`createDistributable` builds the app with its own Java runtime and the core's DLL; `-Pdev`
makes it "Phonon dev" (the author, 2026-12-14: tests run on dev, as on the phone; the
release "Phonon" from GitHub must find its updates itself). `make_shortcut.py --dev` copies
it to `%LOCALAPPDATA%\Programs\Phonon dev` (outside OneDrive) and updates the "Phonon dev"
shortcut on the Desktop and in the Start menu. Its data is `~/Phonon dev`, its keys
`~/.phonon-dev`, and it never checks for updates by itself. The script refuses a build
whose dev flag does not match `--dev`, so the release's place is never overwritten.

Exit codes of `make_shortcut.py`:
- 0: installed; tell the author it is the new version.
- 3: the app is running (Windows cannot replace a running program's files). Nothing was
  changed: ask the author to close Phonon dev, then run the script again (no rebuild needed).
- 2: nothing built (the Gradle step failed; read its output), or the build's dev flag does
  not match (`-Pdev` missing).

To look at a UI change yourself after installing, the `run` skill can start the app and take
a screenshot; say what you looked at and what you saw.
