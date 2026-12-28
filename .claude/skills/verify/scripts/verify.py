"""Run the RULES 2 checks that the current change needs, and print one summary.

    & $py .claude/skills/verify/scripts/verify.py            # what changed vs HEAD (+ new files)
    & $py .claude/skills/verify/scripts/verify.py --since 1336780   # what changed since a commit
    & $py .claude/skills/verify/scripts/verify.py --all      # every check, the regression too
    & $py .claude/skills/verify/scripts/verify.py --plan     # only say what would run, and how long

Which checks follow from which paths (docs/RULES.md 2):
  core/phonon-core, core/Cargo.*  -> cargo tests (core + jni), Kotlin, phonon-py + pytest,
                                     and the receiver's margin + the live regression when src/ or
                                     one of these two tools changed
  core/phonon-api                 -> cargo test of api + jni, Kotlin, phonon-py + pytest
  core/phonon-jni                 -> cargo test of jni, Kotlin
  core/phonon-py                  -> maturin into the main venv, pytest
  apps/                           -> Kotlin: desktopTest + both shells compiled
  apps/desktop, apps/shared (not tests, not Android's part), the Gradle files
                                  -> the window's memory: the PC app built ("Phonon dev") and measured
  python/                         -> pytest
  docs/ and the rest              -> nothing to run

Two lanes run at the same time: Gradle (it builds the jni DLL itself; then the window's memory) and the rest in order
(cargo tests, maturin, pytest, margin, regression). Each check's full output goes to
out/verify/<check>.log; the summary shows the numbers that decide pass / fail.
Exit code: 0 all passed, 1 something failed or the regression differs from the baseline.
"""

import argparse
import os
import re
import subprocess
import sys
import threading
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
LOGS = ROOT / "out" / "verify"
VENV_PY = Path(os.environ["USERPROFILE"]) / ".venvs" / "imgsound" / "Scripts" / "python.exe"
MATURIN = VENV_PY.with_name("maturin.exe")

# expected minutes, said before the run (CLAUDE.md: say how long a command takes)
MINUTES = {"cargo": "1-3", "kotlin": "7-9", "window": "2-3", "maturin": "1", "pytest": "2", "margin": "1", "regress": "5-15"}


# what the PC app is built of: a change there can make its window leave memory behind
PC_APP = ("apps/desktop/", "apps/shared/src/commonMain/", "apps/shared/src/jvmCommonMain/", "apps/shared/src/desktopMain/",
          "apps/shared/build.gradle.kts", "apps/build.gradle.kts", "apps/gradle", "apps/settings.gradle.kts")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", check=True).stdout


def changed_paths(since: str | None) -> list[str]:
    """Paths changed in the working tree vs HEAD (staged or not) plus untracked files; with
    `since`, everything changed from that commit to the working tree."""
    if since:
        paths = git("diff", "--name-only", since).split("\n")
        paths += git("ls-files", "--others", "--exclude-standard").split("\n")
    else:
        paths = []
        for line in git("status", "--porcelain").split("\n"):
            if line.strip():
                p = line[3:]
                paths.append(p.split(" -> ")[-1].strip('"'))   # a rename: its new name
    return sorted({p for p in paths if p})


def plan_for(paths: list[str], everything: bool, regress: bool) -> list[str]:
    core = everything or any(p.startswith(("core/phonon-core/", "core/Cargo.")) for p in paths)
    api = everything or any(p.startswith("core/phonon-api/") for p in paths)
    jni = everything or api or any(p.startswith("core/phonon-jni/") for p in paths)
    pyext = everything or api or any(p.startswith("core/phonon-py/") for p in paths)
    apps = everything or any(p.startswith("apps/") for p in paths)
    python = everything or any(p.startswith("python/") for p in paths)
    receiver = everything or any(p.startswith(("core/phonon-core/src/", "core/phonon-core/examples/stream_regress",
                                              "core/phonon-core/examples/margin"))
                                 for p in paths)
    checks = []
    if core or jni:
        checks.append("cargo")
    if core or jni or apps:
        checks.append("kotlin")
    if everything or any(p.startswith(PC_APP) or p == "python/tools/app_memory.py" for p in paths):
        checks.append("window")
    if core or pyext:
        checks.append("maturin")
    if core or pyext or python:
        checks.append("pytest")
    if receiver and regress:
        checks += ["margin", "regress"]
    return checks


def run(name: str, cmd: list[str], cwd: Path, env: dict | None = None) -> tuple[int, str, float]:
    """Run one command, its whole output into out/verify/<name>.log; (exit code, output, seconds)."""
    t0 = time.time()
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8",
                       errors="replace", env=env)
    out = p.stdout + p.stderr
    (LOGS / f"{name}.log").write_text(out, encoding="utf-8")
    return p.returncode, out, time.time() - t0


def cargo_tests(only_jni: bool) -> dict:
    # (phonon-api with the jni: the apps' calls live there; quick, a few seconds)
    pkgs = ["-p", "phonon-api", "-p", "phonon-jni"] if only_jni else ["-p", "phonon-core", "-p", "phonon-api", "-p", "phonon-jni"]
    # (--no-fail-fast: without it a failing test in one crate or test file hides those after it)
    rc, out, s = run("cargo", ["cargo", "test", "--release", "--no-fail-fast", *pkgs], ROOT / "core")
    passed = sum(int(m) for m in re.findall(r"test result: \w+\. (\d+) passed", out))
    failed = sum(int(m) for m in re.findall(r"test result: \w+\. \d+ passed; (\d+) failed", out))
    return {"ok": rc == 0, "s": s, "text": f"{passed} passed, {failed} failed"}


def kotlin() -> dict:
    t0 = time.time()
    # the full path: cmd does not look in the current folder when the environment sets
    # NoDefaultCurrentDirectoryInExePath (Claude Code's shell does)
    rc, out, s = run("kotlin", ["cmd", "/c", str(ROOT / "apps" / "gradlew.bat"), ":shared:desktopTest", ":app:compileDebugKotlin",
                                ":desktop:compileKotlin", "--console=plain"], ROOT / "apps")
    n = {"tests": 0, "skipped": 0, "failures": 0, "errors": 0}
    fresh = False
    for x in (ROOT / "apps" / "shared" / "build" / "test-results" / "desktopTest").glob("*.xml"):
        suite = ET.parse(x).getroot()
        for k in n:
            n[k] += int(suite.get(k, 0))
        fresh = fresh or x.stat().st_mtime >= t0
    note = "" if fresh else " (up to date: Gradle did not rerun them; these are the last results)"
    text = f"{n['tests']} tests, {n['failures'] + n['errors']} failed, {n['skipped']} skipped{note}"
    if rc != 0 and "BUILD FAILED" in out:
        text += "; BUILD FAILED (see out/verify/kotlin.log)"
    return {"ok": rc == 0 and n["failures"] + n["errors"] == 0, "s": s, "text": text}


def window() -> dict:
    """The built PC app draws its window at every frame: does its memory stay level (DESIGN E94)? Silent."""
    rc, _, s = run("window_build", ["cmd", "/c", str(ROOT / "apps" / "gradlew.bat"), ":desktop:createDistributable", "-Pdev",
                                    "--console=plain"], ROOT / "apps")
    if rc != 0:
        return {"ok": False, "s": s, "text": "the build failed (see out/verify/window_build.log)"}
    rc, out, s2 = run("window", [str(VENV_PY), "tools/app_memory.py"], ROOT / "python")
    return {"ok": rc == 0, "s": s + s2, "text": (out.strip().split("\n") or ["?"])[-1]}


def maturin() -> dict:
    env = dict(os.environ, VIRTUAL_ENV=str(VENV_PY.parents[1]))
    rc, out, s = run("maturin", [str(MATURIN), "develop", "--release", "-m", "phonon-py/Cargo.toml"],
                     ROOT / "core", env)
    return {"ok": rc == 0, "s": s, "text": "phonon_core rebuilt into the main venv" if rc == 0 else "FAILED"}


def pytest() -> dict:
    rc, out, s = run("pytest", [str(VENV_PY), "-m", "pytest", "-q"], ROOT / "python")
    last = [l for l in out.strip().split("\n") if re.search(r"\d+ (passed|failed)", l)]
    return {"ok": rc == 0, "s": s, "text": last[-1].strip("= ") if last else "no result line (see log)"}


def baseline(kind: str) -> str | None:
    """The baseline file `kind`_*.json named in VERSIONS.md's "baselines" row."""
    versions = (ROOT / "docs" / "VERSIONS.md").read_text(encoding="utf-8")
    m = re.search(rf"^\| baselines \|.*?`(?:out/regress/)?({kind}_[^`]+\.json)`", versions, re.M)
    return m.group(1) if m else None


def new_file(kind: str) -> str:
    head = git("rev-parse", "--short", "HEAD").strip()
    dirty = "_dirty" if git("status", "--porcelain").strip() else ""
    return f"../out/regress/{kind}_{head}{dirty}.json"


def margin() -> dict:
    """The receiver's sensitivity, modem by modem (examples/margin.rs, `quick`)."""
    base, new = baseline("margin"), new_file("verify_margin")
    if not base:
        return {"ok": False, "s": 0, "text": "no margin baseline named in VERSIONS.md"}
    ex = ["cargo", "run", "--release", "-p", "phonon-core", "--example", "margin", "--"]
    rc, _, s = run("margin", [*ex, "quick", new], ROOT / "core")
    if rc != 0:
        return {"ok": False, "s": s, "text": "the run failed (see out/verify/margin.log)"}
    rc, out, s2 = run("margin_compare", [*ex, "compare", f"../out/regress/{base}", new], ROOT / "core")
    lines = [" ".join(l.split()) for l in out.split("\n") if "ALL " in l or l.startswith("verdict")]
    return {"ok": rc == 0, "s": s + s2, "text": f"vs {base}: " + "; ".join(lines)[:400]}


def regress() -> dict:
    live = baseline("live")
    if not live:
        return {"ok": False, "s": 0, "text": "no live baseline named in VERSIONS.md"}
    base, new = f"../out/regress/{live}", new_file("verify")
    ex = ["cargo", "run", "--release", "-p", "phonon-core", "--example", "stream_regress", "--"]
    rc, out, s = run("regress", [*ex, "run", new], ROOT / "core")
    if rc != 0:
        return {"ok": False, "s": s, "text": "the run failed (see out/verify/regress.log)"}
    rc, cmp_out, s2 = run("regress_compare", [*ex, "compare", base, new], ROOT / "core")
    line = next((l for l in cmp_out.split("\n") if "the same" in l), "no compare line")
    diff = re.search(r"(\d+) different", line)
    verdict = next((l for l in cmp_out.split("\n") if l.startswith("verdict")), "no verdict")
    return {"ok": rc == 0 and diff is not None and diff.group(1) == "0", "s": s + s2,
            "text": f"vs {live}: {line.strip()}; {verdict}"}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--since", help="a commit: check everything changed since it")
    ap.add_argument("--all", action="store_true", help="every check")
    ap.add_argument("--no-regress", action="store_true", help="skip the margin and the live regression (6-17 min)")
    ap.add_argument("--plan", action="store_true", help="only print what would run")
    a = ap.parse_args()

    paths = changed_paths(a.since)
    checks = plan_for(paths, a.all, not a.no_regress)
    print(f"changed: {len(paths)} paths" + (f" ({', '.join(sorted({p.split('/')[0] for p in paths}))})" if paths else ""))
    if not checks:
        print("nothing to run for these paths (docs or other files only)" if paths else
              "nothing changed vs HEAD: use --since COMMIT or --all")
        return 0
    lane_b = [c for c in checks if c in ("kotlin", "window")]      # (one Gradle at a time)
    lane_a = [c for c in checks if c not in lane_b]
    est = " + ".join(f"{c} ~{MINUTES[c]} min" for c in lane_a)
    est_b = " + ".join(f"{c} ~{MINUTES[c]} min" for c in lane_b)
    print(f"plan: [{est or '-'}] in parallel with [{est_b or '-'}]")
    if a.plan:
        return 0

    LOGS.mkdir(parents=True, exist_ok=True)
    only_jni = not a.all and not any(p.startswith(("core/phonon-core/", "core/Cargo.")) for p in paths)
    jobs = {"cargo": lambda: cargo_tests(only_jni), "kotlin": kotlin, "window": window, "maturin": maturin,
            "pytest": pytest, "margin": margin, "regress": regress}
    results: dict[str, dict] = {}

    def lane(names: list[str]) -> None:
        for n in names:
            try:
                results[n] = jobs[n]()
            except Exception as e:            # a check that cannot even start is a failure, said
                results[n] = {"ok": False, "s": 0, "text": f"could not run: {e}"}
            r = results[n]
            print(f"  done: {n} {'OK' if r['ok'] else 'FAIL'} ({r['s'] / 60:.1f} min)", flush=True)

    threads = [threading.Thread(target=lane, args=(l,)) for l in (lane_a, lane_b) if l]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    print("\n| check | result | min | details |\n|---|---|---|---|")
    for n in checks:
        r = results[n]
        print(f"| {n} | {'OK' if r['ok'] else 'FAIL'} | {r['s'] / 60:.1f} | {r['text']} |")
    print(f"\nlogs: out/verify/<check>.log")
    return 0 if all(results[n]["ok"] for n in checks) else 1


if __name__ == "__main__":
    sys.exit(main())
