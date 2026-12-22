---
name: verify
description: Run the checks a Phonon change needs (docs/RULES.md 2) and get one summary table - cargo tests, Kotlin desktopTest + both app shells, phonon-py + pytest, and the live-recording regression against the baseline in VERSIONS.md. Use it once before every commit that touches code in core/, apps/ or python/ (while working, run only the tests of what changed), when the author asks "does it work", "run the tests", "check it", or when you need evidence that a change broke nothing (e.g. "comments only" -> the regression must be identical).
---

# verify

One script decides which checks the change needs (from the changed paths), runs them in two
parallel lanes and prints a table. Use it instead of typing the cargo / Gradle / pytest /
stream_regress commands by hand: the same steps every time, the numbers summed for you, and
every full log kept in `out/verify/<check>.log`.

## Run

From the repository root, in PowerShell (`$py` = the main venv, CLAUDE.md 5):

```powershell
& $py .claude/skills/verify/scripts/verify.py --plan     # what would run and how long (seconds)
& $py .claude/skills/verify/scripts/verify.py            # the change vs HEAD, new files included
```

Options: `--since COMMIT` (everything changed since a commit, e.g. after it was committed),
`--all` (every check), `--no-regress` (skip the live regression, 4-12 min, when the change cannot
touch the receiver and you say so).

Say the plan's time to the author before a long run (CLAUDE.md 3). Run it in the background
when it is over ~2 minutes and keep working; you are told when it ends.

## Read the result

- Every row `OK` and exit code 0: report the table's numbers (tests passed, regression line).
- `FAIL`: open `out/verify/<check>.log`, find the cause, fix the code (never the test to match
  the code, RULES 1). If a test's expectation was wrong, show the spec rule that says so.
- `regress` FAIL with "N different": not automatically a bug. If the change was meant to alter
  decoding, show which transmissions got better or worse (`compare` output in
  `out/verify/regress_compare.log`) and let the author decide (RULES 2). If it was not meant to
  (comments, refactor), it is a bug.
- Kotlin "up to date": Gradle saw nothing new to test; the numbers are the last run's.

## What it does not cover

Simulations (`stream_regress sim`, ~8 min), memory (`PHONON_HEAP=1`), real-time and long
transmissions, transmitter-audio hashes (`tx_check`), the monkey UI hunt: run those by hand
from RULES 2 when the change is about them. Live tests on the phone and radios need the author.
