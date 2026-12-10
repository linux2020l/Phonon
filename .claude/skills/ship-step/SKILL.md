---
name: ship-step
description: Finish a self-contained step of Phonon work the project's way - check line endings and out/, review what is staged, commit with the project's message style and attribution lines, and save the state to memory; push only when the person asks for it at that moment. Use it at the end of every step the author approved, whenever you are about to run git commit in this repository, or when the author says "commit", "push", "закоміть", "запуш".
---

# ship-step

At the end of each self-contained step: commit. Push only when the person says so at that
moment (the maintainer, 2026-12-10: never push without them; a pushed mistake is public, a
local commit can still be fixed). Anyone else follows the git habit in their own
CLAUDE.local.md. This is the order that keeps it safe.

## 1. Checks were run

The step's checks are green: their result READ before the commit, never assumed (2026-12-10:
a commit said "0 failed" with 3 failing). The `verify` skill, or the RULES 2 rows the change needs. If
something was skipped, the commit message says so: a commit never claims a check it did not run.

## 2. Clean working copy

```powershell
python .claude/hooks/precommit_check.py          # CRLF in changed files? out/ staged?
python .claude/hooks/precommit_check.py --fix    # CRLF -> LF (only the changed files)
```

The same check runs as a hook before any `git commit` and blocks it on a problem. Edit files
in a way that keeps LF (the Edit / Write tools do; in Python open with `newline=""`).

## 3. Stage only the step, then look at it

Stage the step's paths (`git add docs apps/...`), not unrelated changes. Then:

```powershell
git diff --cached --stat
```

Read it: every file belongs to the step; no `out/`, no recordings, no personal data (real name,
email, callsign, location, a user path like C:\Users\<name>), no secrets. Renames show as
renames (use `git mv`).

## 4. Commit message

English. Subject: what changed and why it matters, with the DECISIONS / ROADMAP id when there
is one (`Android: the old screens removed, one launcher entry (DECISIONS I5 done)`). Body:
the why, what was checked with numbers (`desktopTest 69/0 failed, regress 171 same /
0 different`), what was not. Attribution lines (Co-Authored-By, Claude-Session): the
committer's own rule in their CLAUDE.local.md decides; with no such rule, end with the lines
the session's system reminder gives, exactly as given there.

## 5. Tell, push only when asked

Tell the user, in their chat language (CLAUDE.local.md): the commit id, what it holds, the
check numbers, and "committed, not pushed" (how many commits wait: `git status -sb`). Only
when they say "push" / "запуш" at that moment:

```powershell
git push origin main
```

## 6. Memory

Memory keeps the CURRENT state only, in one small file (for the maintainer:
`current-state.md`, ~2 KB). After the commit, REWRITE that file (never append to it, never start
a new dated status file): what the last commit holds, what is open or uncommitted, what is next,
anything waiting for the author. What is done lives in git, DECISIONS and VERSIONS; a new idea
or open item goes into docs/ROADMAP.md, not into memory. A fresh session starts from that file.
