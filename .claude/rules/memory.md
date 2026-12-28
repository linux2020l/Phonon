---
paths:
  - "apps/**/*.kt"
  - "apps/**/*.kts"
  - "core/**/*.rs"
---

# Memory: what a change here must keep

The PC app once held 11.4 GB after an evening and starved the machine; the Java heap was 26 MB of it
(DESIGN E94). It had been "fixed" before, checked in the wrong program. So:

**Writing**
- A native object (Skia's `Bitmap`, `Image`, `Codec`, `Data`, `Surface`; a stream, a line, a core handle) made for a
  moment is closed at once: `use { }`. Java's collector sees a few bytes of it and is in no hurry.
- A picture made anew many times a second frees the one before (`PlatformImages.release`, as the waterfall does). Never
  one that another screen may still draw.
- Every list, map, queue and cache that lives as long as the app or a session has a cap, or a comment that says what
  empties it. The same for a `Vec` / `BTreeMap` in a receiver or the link.
- A size read from the air is checked against its cap before anything is allocated.
- No raw audio kept as f64, no whole recording in memory (docs/RULES.md 1).
- An endless animation draws the window at every frame of the screen (165 a second here): only while it says something.

**Checking** (say the numbers; "it should be fine" is not a check)
- The way the window is drawn (Skiko or JVM options, the Compose version, an endless animation, the launcher): build it, then
  `& $py tools/app_memory.py` (from `python/`, 1 min). Only the BUILT program shows the driver's leaks: `gradlew run`,
  tests and `java.exe` do not. `verify` does it (the row `window`) when the PC app's code changes.
- The link, its screen's model, a picture's way: `LinkTest.aLongTalkKeepsTheMemoryLevel` (in the Kotlin suite) sees ~5 MB and more
  lost for a picture each way. A smaller leak, the drawing and a list that grows slowly it does not see: measure those yourself.
- A new memory test is shown a planted leak first: one that stays green then is worth nothing.
- A receiver, the link, a cache: the same input for longer. Memory is flat in time, not only small
  (`PHONON_HEAP=1`, docs/RULES.md 2).
- Look at the process's private memory, not at the Java heap alone.
- A leak is called cured when the test that showed it is run again on the same program and is flat.
