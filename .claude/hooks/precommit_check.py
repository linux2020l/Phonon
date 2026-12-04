"""Checks before a commit: no CRLF line endings in changed files, nothing from out/.

    python .claude/hooks/precommit_check.py          # report (exit 1 if a problem)
    python .claude/hooks/precommit_check.py --fix    # turn CRLF into LF in the changed files
    python .claude/hooks/precommit_check.py --hook   # as a Claude Code PreToolUse hook

Why: .gitattributes keeps LF in the repository AND the working copy (eol=lf). Git converts a
CRLF file when it is added, so the repository stays clean, but the working copy keeps CRLF
(Windows tools write it) and every later git command warns about it. out/ holds recordings,
regression results and backups: never committed (CLAUDE.md 3), though only `git add -f`
could add it (.gitignore).

As a hook (.claude/settings.json) it sees every shell command before it runs and acts only
on `git commit`. It checks the changed and new files, not only the staged ones: in
`git add -A && git commit` the add has not happened yet when the hook runs. Exit code 2
blocks the command; its message goes back to Claude.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True,
                          encoding="utf-8", errors="replace").stdout


def changed_files() -> list[Path]:
    """Changed (staged or not) and untracked files that exist; renames by their new name."""
    out = []
    for line in git("status", "--porcelain", "--untracked-files=all").split("\n"):
        if len(line) > 3:
            p = ROOT / line[3:].split(" -> ")[-1].strip('"')
            if p.is_file():
                out.append(p)
    return out


def with_crlf(files: list[Path]) -> list[Path]:
    bad = []
    for p in files:
        b = p.read_bytes()
        if b"\r\n" in b and b"\0" not in b:     # (a NUL byte: binary, not ours to touch)
            bad.append(p)
    return bad


def problems(command: str = "") -> list[str]:
    msgs = []
    crlf = with_crlf(changed_files())
    if crlf:
        names = ", ".join(str(p.relative_to(ROOT)).replace("\\", "/") for p in crlf[:8])
        more = f" and {len(crlf) - 8} more" if len(crlf) > 8 else ""
        msgs.append(f"CRLF line endings in {len(crlf)} changed file(s): {names}{more}. "
                    f"Fix: python .claude/hooks/precommit_check.py --fix")
    staged_out = [p for p in git("diff", "--cached", "--name-only").split("\n") if p.startswith("out/")]
    if staged_out:
        msgs.append(f"out/ is staged ({', '.join(staged_out[:5])}): never committed. "
                    f"Unstage: git restore --staged out/")
    if re.search(r"git\s+add\s+[^;&|]*(-f\b|--force)[^;&|]*\bout/", command):
        msgs.append("`git add -f out/...`: out/ is never committed (CLAUDE.md 3)")
    return msgs


def main() -> int:
    if "--fix" in sys.argv:
        fixed = with_crlf(changed_files())
        for p in fixed:
            p.write_bytes(p.read_bytes().replace(b"\r\n", b"\n"))
        print(f"LF now in {len(fixed)} file(s)")
        return 0
    command = ""
    if "--hook" in sys.argv:
        try:
            command = json.load(sys.stdin).get("tool_input", {}).get("command", "")
        except (ValueError, AttributeError):
            return 0                            # not a shell command: nothing to check
        if not re.search(r"\bgit\s+(-C\s+\S+\s+)?commit\b", command):
            return 0
    msgs = problems(command)
    if not msgs:
        if "--hook" not in sys.argv:
            print("OK: no CRLF in changed files, nothing from out/")
        return 0
    print("Commit blocked by .claude/hooks/precommit_check.py:\n- " + "\n- ".join(msgs), file=sys.stderr)
    return 2 if "--hook" in sys.argv else 1


if __name__ == "__main__":
    sys.exit(main())
