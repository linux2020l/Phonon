---
name: ship-step
description: Finish a self-contained step of Phonon work the project's way - check line endings and out/, review what is staged, commit with the project's message style and attribution lines, push to origin main, and save the state to memory. Use it at the end of every step the author approved (CLAUDE.local.md: the maintainer commits and pushes without asking), whenever you are about to run git commit in this repository, or when the author says "commit", "push", "закоміть", "запуш".
---

# ship-step

The maintainer's rule (their CLAUDE.local.md): at the end of each self-contained step, commit
and push to `origin main` without asking. Anyone else follows the git habit in their own
CLAUDE.local.md (for example, push to a branch of a fork). This is the order that keeps it safe.

## 1. Checks were run

The step's checks are green (the `verify` skill, or the RULES 2 rows the change needs). If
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

## 5. Push and tell

```powershell
git push origin main
```

Then tell the user, in their chat language (CLAUDE.local.md): the commit id, what it holds, the check numbers.

## 6. Memory

Memory keeps the CURRENT state only, in one small file (for the maintainer:
`current-state.md`, ~2 KB). After the commit, REWRITE that file (never append to it, never start
a new dated status file): what the last commit holds, what is open or uncommitted, what is next,
anything waiting for the author. What is done lives in git, DECISIONS and VERSIONS; a new idea
or open item goes into docs/ROADMAP.md, not into memory. A fresh session starts from that file.
