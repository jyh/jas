#!/usr/bin/env python3
"""Run every scripts/ invocation that .github/workflows/test.yml runs, before a push.

WHY THIS EXISTS
---------------
CI runs a few hundred `python scripts/...` and `bash scripts/...` lines, spread
over many jobs and inside multi-line `run:` blocks. A grep for `- run:` finds
fewer than half of them: it saw 72 of 189 on 2026-11-17, and it missed
`check_cbindgen_freshness`, so #966 went red after its bytes were public. This
tool PARSES the workflow (every line of every `run:` block) and runs each
invocation from the repo root. On 2026-11-18 it caught two of the author's own
defects before a push: an encoding-hygiene finding, and a frozen-app drift row
the change owed.

WHAT IT DOES
------------
* Lists the distinct invocations (`--list`), or runs them all.
* With `--compare-ref REF` (default `origin/main`), re-runs every failure in a
  clean worktree of REF. A failure there too is ENVIRONMENT or pre-existing (a
  log the CI job produces, a forge call, a toolchain). A failure only on this
  tree is YOURS, and only those make the exit code 1.
* Sets RANGE to `REF..HEAD`, as the CI steps that read a range expect. Run it
  from inside the repo's venv (`source .venv/bin/activate`): the steps resolve
  `python` from PATH, as CI's do.

WHAT IT DOES NOT DO, SAID HERE SO A GREEN IS NOT READ AS CI's
-------------------------------------------------------------
* By default it skips every script that calls a bare `cargo` (named in the
  output). `--cargo` runs them too, and only with CARGO_TARGET_DIR set in the
  environment: a box whose builds must not land in the repo's own `target/`
  names its build directory, or the mode refuses by name (rc 2). Those scripts
  run `cargo run`/`cargo test`, which read CARGO_TARGET_DIR themselves. The
  ref worktree builds into the same directory, so a failure re-run rebuilds.
  `--cargo` raises the per-invocation timeout to 1800 s unless `--timeout`
  says otherwise. Even then it runs only scripts/ lines: CI's own `cargo test`
  steps are not among them.
* It runs nothing that is not a scripts/ invocation: no `cargo`, `swift`,
  `pytest`, `dotnet` or `wasm-pack` line, and no other workflow file.
* A step that reads a log an earlier CI step writes (`--log`/`--xunit` naming a
  file a `tee` or `>` line produces) is ENV when that file is absent here: it is
  listed with the file it lacks and NOT RUN, so it is neither a pass nor YOURS
  (row 230). The producers are derived from the workflow at run time. A
  consumer reading CI output some other way still fails on both sides and reads
  as BOTH. A stale copy of the file left on disk makes the step run against it.
* It cannot see platform behaviour (the Windows console, a case-insensitive
  file system).
* It sets GITHUB_REPOSITORY from `origin`'s URL (owner/repo only) when the
  environment has none, as CI does, so `check_pr_descriptions.py --open` runs
  rather than refusing for a missing variable (row 245).
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "test.yml"
_INVOCATION = re.compile(r"^(python3?|bash) +scripts/(\S+)")


def logical_lines(block: str):
    """A `run:` block's commands: each line, with a backslash-continued line
    joined to the lines it continues (row 322: `check_native_backend_lane.py \\`
    was run with a literal backslash, and its two invocations read as one)."""
    buf = ""
    for line in block.splitlines():
        s = line.strip()
        if s.endswith("\\"):
            buf += s[:-1].rstrip() + " "
            continue
        yield (buf + s).strip()
        buf = ""
    if buf.strip():
        yield buf.strip()


def invocations(workflow_text: str) -> list[str]:
    """Every distinct scripts/ invocation in the workflow's `run:` blocks, in
    first-seen order: each LINE of a block, never only the block's first."""
    import yaml
    doc = yaml.safe_load(workflow_text) or {}
    seen: dict[str, None] = {}
    for job in (doc.get("jobs") or {}).values():
        for step in (job or {}).get("steps") or []:
            for s in logical_lines(str((step or {}).get("run", ""))):
                if _INVOCATION.match(s):
                    seen.setdefault(s, None)
    return list(seen)


def script_of(cmd: str) -> str:
    return _INVOCATION.match(cmd).group(2)


def _file_args(cmd: str) -> list[str]:
    """The arguments after the script that read as files (a `.` or `/` in a
    word that is not a flag); `rust` or `$RANGE` never do."""
    import shlex
    try:
        argv = shlex.split(cmd)
    except ValueError:
        return []
    return [a for a in argv[2:] if not a.startswith("-") and ("." in a or "/" in a)]


def skipped_inputs(cmd: str, skipped: list[str], exists) -> list[str]:
    """The files `cmd` names that a SKIPPED invocation also names, absent here.
    Non-empty means the step reads what only a skipped step writes (row 322:
    `check_geometry_checkers.py --reconcile checker-report.json` and the bare-cargo
    cross_language_algorithms.py), so it is NOT RUN, never BOTH."""
    named = {a for s in skipped for a in _file_args(s)}
    return list(dict.fromkeys(a for a in _file_args(cmd) if a in named and not exists(a)))


def python3_works(bash: str, cwd: Path, env: dict, runner=subprocess.run) -> bool:
    """Whether `python3` in the shell is a working Python 3. On the Windows box
    it is the Microsoft Store alias, which exits 49 (row 322)."""
    probe = 'python3 -c "import sys; sys.exit(0 if sys.version_info[0] == 3 else 1)"'
    return runner([bash, "-c", probe], cwd=cwd, env=env, capture_output=True, text=True).returncode == 0


def as_run(cmd: str, python3_ok: bool) -> str:
    """The line as this box runs it: a `python3` line under `python` when this
    shell's `python3` is not a working Python 3 (the pre-flight proved `python`
    is). The run prints each line it rewrote."""
    if not python3_ok and cmd.startswith("python3 "):
        return "python " + cmd[len("python3 "):]
    return cmd


# A script that BUILDS: its subprocess argv starts with cargo. Not the bare word:
# lane_report.py names "cargo" only to explain an absent toolchain, and this
# file names it in its own needle, so both read as builders and were skipped
# (this tool's own --self-test step never ran here until 2026-11-19).
# The cross-language drivers ask `lane_report.py` for their tool, which builds it; that
# file holds the argv and is no builder itself, because its own step builds nothing.
_CARGO_ARGV = "[" + '"cargo",'  # built, so this file does not spell its own needles
_ASKS_FOR_A_TOOL = "lane_report." + "rust_tool("
_IS_THE_HELPER = "def " + "rust_tool("


def calls_cargo(script: Path) -> bool:
    try:
        text = script.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False
    return _ASKS_FOR_A_TOOL in text or (_CARGO_ARGV in text and _IS_THE_HELPER not in text)


def partition(cmds: list[str], is_cargo, with_cargo: bool) -> tuple[list[str], list[str]]:
    """(to run, skipped), each in first-seen order. Without `--cargo` a script
    that calls a bare cargo is skipped; with it, nothing is."""
    if with_cargo:
        return list(cmds), []
    skipped = [c for c in cmds if is_cargo(c)]
    return [c for c in cmds if c not in skipped], skipped


def cargo_refusal(env: dict, with_cargo: bool) -> str | None:
    """Why `--cargo` cannot run here, or None. A run that builds must name where."""
    if with_cargo and not env.get("CARGO_TARGET_DIR"):
        return ("--cargo needs CARGO_TARGET_DIR set to the build directory this box uses; "
                "without it the cargo scripts would build into jas_dioxus/target")
    return None


def footer(with_cargo: bool, target: str = "") -> str:
    if with_cargo:
        return (f"  (scripts/ steps only, bare-cargo scripts INCLUDED, built in {target}; "
                "CI's own cargo/swift steps are not scripts/ lines: see this file's docstring)")
    return "  (scripts/ steps only, bare-cargo scripts skipped: not CI's green; see this file's docstring)"


# A file a NON-scripts CI line writes: `... | tee FILE` or `... > FILE`. A digit or
# `&` before the `>` is a descriptor redirect (`2>&1`), never a file.
_PRODUCER = re.compile(r"\btee(?:\s+-a)?\s+([^\s|;&)]+)|(?<![0-9&>])>>?\s*([^\s|;&)]+)")
_INPUT_FLAGS = ("--log", "--xunit")


def produced_files(workflow_text: str) -> set[str]:
    """Every file a CI `run:` line writes by `tee` or `>`, outside scripts/ lines.
    A step that reads one of these reads CI's output, which a local run lacks."""
    import yaml
    doc = yaml.safe_load(workflow_text) or {}
    out: set[str] = set()
    for job in (doc.get("jobs") or {}).values():
        for step in (job or {}).get("steps") or []:
            for s in logical_lines(str((step or {}).get("run", ""))):
                if _INVOCATION.match(s):
                    continue
                for m in _PRODUCER.finditer(s):
                    f = (m.group(1) or m.group(2)).strip("'\"")
                    if f and f != "/dev/null" and not f.startswith("$"):
                        out.add(f)
    return out


def ci_only_inputs(cmd: str, produced: set[str], exists) -> list[str]:
    """The `--log`/`--xunit` inputs of `cmd` that only a CI step writes and that
    are ABSENT here. Non-empty means the step is ENV locally: it is listed, not
    run, and never counted as YOURS. A present file means the step runs."""
    import shlex
    try:
        argv = shlex.split(cmd)
    except ValueError:
        return []
    hits = []
    for flag, val in zip(argv, argv[1:]):
        if flag in _INPUT_FLAGS and val in produced and not exists(val):
            hits.append(val)
    return hits


_GITHUB_REMOTE = re.compile(r"github\.com[:/]([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?/?$")


def repo_slug(url: str) -> str | None:
    """The `owner/repo` of a GitHub remote URL, or None. Only the two path
    segments after the host are kept, so a credential in the URL's userinfo
    never reaches the slug (row 245)."""
    m = _GITHUB_REMOTE.search(url.strip())
    return f"{m.group(1)}/{m.group(2)}" if m else None


def classify(rc_here, rc_ref) -> str:
    """One failure's kind: `rc_ref` None means the ref was not run."""
    if rc_here == 0:
        return "PASS"
    if rc_ref is None:
        return "FAIL"
    return "BOTH" if rc_ref != 0 else "MINE"


def _is_wsl_launcher(p) -> bool:
    """A bash.exe in System32 or a WindowsApps alias directory starts WSL."""
    return p.parent.name.lower() in ("system32", "windowsapps")


def resolve_bash(platform: str, which, is_file) -> str | None:
    """The bash each step runs under, or None when this box has none CI would use.

    Elsewhere it is the bare `bash`, as CI's ubuntu and macOS steps run. On
    Windows a bare "bash" is found by CreateProcess, which searches System32
    BEFORE PATH, so it starts the WSL launcher: a Linux shell with no `python`,
    in which a linked worktree is not a repository (row 322). CI's Windows
    steps run under Git Bash, so this takes PATH's bash only when it is not
    the WSL launcher, else the Git Bash beside `git` (`<Git>/cmd/git.exe`,
    `<Git>/mingw64/bin/git.exe` and `<Git>/bin/git.exe` all reach it)."""
    if platform != "win32":
        return "bash"
    from pathlib import PureWindowsPath
    seen = []
    if which("bash"):
        seen.append(PureWindowsPath(which("bash")))
    if which("git"):
        for up in list(PureWindowsPath(which("git")).parents)[:3]:
            seen += [up / "bin" / "bash.exe", up / "usr" / "bin" / "bash.exe"]
    for p in seen:
        if not _is_wsl_launcher(p) and is_file(p):
            return str(p)
    return None


_PREFLIGHT = ('command -v python >/dev/null 2>&1 || { echo "NO python"; exit 127; }; '
              'git rev-parse --git-dir >/dev/null 2>&1 || { echo "NO git"; exit 128; }; uname -s')


def preflight(bash: str, cwd: Path, env: dict, runner=subprocess.run) -> str | None:
    """Why the steps cannot run under `bash` in `cwd`, or None. Every step calls
    `python` or reads the tree with git; a shell that can do neither would fail
    every step on both sides, and the run would read YOURS 0 (row 322)."""
    r = runner([bash, "-c", _PREFLIGHT], cwd=cwd, env=env, capture_output=True, text=True)
    out = (r.stdout or "").strip()
    if r.returncode == 0:
        return None
    if "NO python" in out:
        return f"the shell {bash} finds no `python` on its PATH, which CI's steps call"
    if "NO git" in out:
        return f"the shell {bash} cannot read {Path(cwd).as_posix()} as a git repository"
    return f"the shell {bash} failed its pre-flight (rc {r.returncode}): {out or (r.stderr or '').strip()}"


BASH = "bash"  # main() resolves it for this platform before any step runs


def run(cmd: str, cwd: Path, env: dict, log: Path, timeout: int):
    with open(log, "w", encoding="utf-8", newline="") as fh:
        try:
            return subprocess.run([BASH, "-c", cmd], cwd=cwd, env=env, stdout=fh,
                                  stderr=subprocess.STDOUT, timeout=timeout).returncode
        except subprocess.TimeoutExpired:
            return "TIMEOUT"


@contextmanager
def step_tmpdir():
    """A fresh temporary directory for the steps' TMPDIR, removed on exit
    even when the body raises."""
    d = Path(tempfile.mkdtemp(prefix="test-yml-tmp-"))
    try:
        yield d
    finally:
        shutil.rmtree(d, ignore_errors=True)


def self_test() -> int:
    failures: list[str] = []
    ran: list[str] = []

    def check(cond, label):
        ran.append(label)
        if not cond:
            failures.append(label)

    wf = (
        "jobs:\n"
        "  a:\n"
        "    steps:\n"
        "      - run: python scripts/one.py --self-test\n"
        "      - name: a block\n"
        "        run: |\n"
        "          echo hi\n"
        "          python3 scripts/two.py --range \"$RANGE\"\n"
        "          bash scripts/three.sh\n"
        "          cd jas_dioxus && cargo test\n"
        "  b:\n"
        "    steps:\n"
        "      - uses: actions/checkout@v4\n"
        "      - run: python scripts/one.py --self-test\n"
        "      - run: pythonx scripts/not_one.py\n"
    )
    got = invocations(wf)
    check(got == ["python scripts/one.py --self-test", 'python3 scripts/two.py --range "$RANGE"',
                  "bash scripts/three.sh"], f"a block's every line, deduped, in order: {got}")
    check(script_of('python3 scripts/two.py --range "$RANGE"') == "two.py", "the script name")
    check([classify(0, None), classify(1, None), classify(1, 1), classify(1, 0), classify("TIMEOUT", 0)]
          == ["PASS", "FAIL", "BOTH", "MINE", "MINE"], "the four kinds, a timeout counted as a failure")
    # The live workflow: a real population, and the step a `- run:` grep missed.
    live = invocations(WORKFLOW.read_text(encoding="utf-8"))
    check(len(live) >= 150, f"live invocations found: {len(live)} (a floor, never a target)")
    check(any("check_cbindgen_freshness" in c for c in live),
          "control: the list holds check_cbindgen_freshness (the #966 miss)")
    builders = {script_of(c) for c in live if calls_cargo(ROOT / "scripts" / script_of(c))}
    check({"cross_language_algorithms.py", "cross_language_commutativity.py", "cross_language_workspace.py",
           "check_native_core_tests.py"} <= builders,
          f"control: the live builders include the cargo-run scripts: {sorted(builders)}")
    check(not builders & {"run_test_yml_steps.py", "lane_report.py"},
          f"a script naming cargo without running it is not skipped: {sorted(builders)}")
    # --cargo: the bare-cargo scripts are included, and only behind a named target dir.
    cmds3 = ["python scripts/a.py", "python scripts/c.py --x", "bash scripts/b.sh"]
    is_c = lambda c: script_of(c) == "c.py"
    check(partition(cmds3, is_c, False) == (["python scripts/a.py", "bash scripts/b.sh"], ["python scripts/c.py --x"]),
          "default: a cargo script is skipped and named")
    check(partition(cmds3, is_c, True) == (cmds3, []), "--cargo: every invocation runs, in order, none skipped")
    r = cargo_refusal({}, True)
    check(r is not None and "CARGO_TARGET_DIR" in r, f"--cargo without CARGO_TARGET_DIR is refused by name: {r!r}")
    check(cargo_refusal({"CARGO_TARGET_DIR": ""}, True) is not None, "an EMPTY CARGO_TARGET_DIR is refused too")
    check(cargo_refusal({"CARGO_TARGET_DIR": "/v/t"}, True) is None, "--cargo with a target dir runs")
    check(cargo_refusal({}, False) is None, "no --cargo: nothing to refuse")
    check("skipped" in footer(False) and "skipped" not in footer(True) and "/v/t" in footer(True, "/v/t"),
          f"the footer names the mode: {footer(False)!r} / {footer(True, '/v/t')!r}")
    # Row 230: a step that reads a file only a CI step writes is ENV here, never YOURS.
    wf2 = (
        "jobs:\n"
        "  a:\n"
        "    steps:\n"
        "      - run: |\n"
        "          (cd x && cargo test) 2>&1 | tee rust-test.log\n"
        "          python scripts/reads.py --log rust-test.log\n"
        "          swift test > swift-test.log 2>&1 || rc=$?\n"
        "          python3 scripts/reads2.py --log swift-test.log --xunit out.xml\n"
        "          python scripts/plain.py --log mine.log\n"
    )
    prod = produced_files(wf2)
    check(prod == {"rust-test.log", "swift-test.log"}, f"producers are tee and > lines, not scripts/ lines: {sorted(prod)}")
    none = lambda p: False
    check(ci_only_inputs("python scripts/reads.py --log rust-test.log", prod, none) == ["rust-test.log"],
          "a step reading a tee'd log that is absent here is ENV")
    check(ci_only_inputs("python3 scripts/reads2.py --log swift-test.log --xunit out.xml", prod, none) == ["swift-test.log"],
          "a > log is a producer too; an --xunit no line writes is not one")
    check(ci_only_inputs("python scripts/plain.py --log mine.log", prod, none) == [],
          "a log no CI line writes is not ENV: the step runs and can red")
    check(ci_only_inputs("python scripts/reads.py --log rust-test.log", prod, lambda p: True) == [],
          "the same log PRESENT here: the step runs, never skipped")
    live_prod = produced_files(WORKFLOW.read_text(encoding="utf-8"))
    live_env = sorted({script_of(c) for c in live if ci_only_inputs(c, live_prod, none)})
    # Row 322: check_native_backend_lane.py joins row 228's four once its
    # backslash-continued lines are read whole (`--log native-lane.log`, tee'd).
    want_env = ["check_native_backend_lane.py", "check_rust_suite_ran.py", "check_swift_suite_ran.py",
                "check_title_oracle_ran.py", "check_wasm_canvas_count.py"]
    check(live_env == want_env, f"the live CI-only consumers are row 228's four scripts and the backend lane: {live_env}")
    check(not any(ci_only_inputs(c, live_prod, none) for c in live if "check_cbindgen_freshness" in c),
          "control: a step with no CI-only input is not ENV")
    # Row 245: GITHUB_REPOSITORY from origin, the owner/repo slug only.
    for url, want in [("https://github.com/jyh/jas.git", "jyh/jas"), ("https://github.com/jyh/jas", "jyh/jas"),
                      ("git@github.com:jyh/jas.git", "jyh/jas"), ("ssh://git@github.com/jyh/jas.git", "jyh/jas"),
                      ("https://x-access-token:SECRET@github.com/jyh/jas.git", "jyh/jas"),
                      ("/Volumes/backup/jas.git", None), ("https://gitlab.com/jyh/jas.git", None), ("", None)]:
        got = repo_slug(url)
        check(got == want, f"repo_slug({url.replace('SECRET', '***')!r}) is {got!r}, want {want!r}")
    check("SECRET" not in str(repo_slug("https://x-access-token:SECRET@github.com/jyh/jas.git")),
          "a credential in the URL never reaches the slug")
    # Row 322: on Windows a bare "bash" is found by CreateProcess, which searches
    # System32 BEFORE PATH, so every step ran under the WSL launcher (measured on
    # the Windows box 2026-11-28: `uname -s` read Linux, `python` was absent, and
    # a linked worktree was not a repository, so each step failed on BOTH sides
    # and the run read YOURS 0). CI's Windows steps run under Git Bash.
    found = lambda table: (lambda name: table.get(name))
    git_bash = r"C:\Program Files\Git\bin\bash.exe"
    on_disk = {git_bash.lower(), r"C:\Program Files\Git\usr\bin\bash.exe".lower()}
    is_f = lambda p: str(p).lower() in on_disk
    got = resolve_bash("win32", found({"bash": r"C:\Windows\System32\bash.exe",
                                       "git": r"C:\Program Files\Git\cmd\git.exe"}), is_f)
    check(str(got).lower() == git_bash.lower(),
          f"win32, PATH's bash is System32's WSL launcher: the Git Bash beside git is used: {got!r}")
    got = resolve_bash("win32", found({"bash": r"C:\Program Files\Git\usr\bin\bash.exe"}), is_f)
    check(str(got).lower().endswith(r"git\usr\bin\bash.exe"), f"win32 under Git Bash's own PATH: its bash: {got!r}")
    got = resolve_bash("win32", found({"bash": r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\bash.exe",
                                       "git": r"C:\Program Files\Git\mingw64\bin\git.exe"}), is_f)
    check(str(got).lower() == git_bash.lower(),
          f"win32, a WindowsApps bash is the WSL launcher too; a mingw64 git still finds Git Bash: {got!r}")
    got = resolve_bash("win32", found({"bash": r"C:\Windows\System32\bash.exe"}), is_f)
    check(got is None, f"win32 with only the WSL launcher: no bash CI would use, so None: {got!r}")
    check(resolve_bash("linux", found({}), is_f) == "bash", "elsewhere the bare bash, as CI's ubuntu and macOS steps run")
    # The pre-flight: the shell must find `python` (what CI's lines call) and
    # see the tree as a repository, or no step's verdict means anything.
    reply = lambda rc, out: (lambda *a, **k: subprocess.CompletedProcess(a, rc, stdout=out, stderr=""))
    r = preflight("bash", ROOT, {}, runner=reply(127, "NO python\n"))
    check(r is not None and "python" in r, f"a shell with no python is refused by name: {r!r}")
    r = preflight("bash", ROOT, {}, runner=reply(128, "NO git\n"))
    check(r is not None and "repository" in r, f"a tree the shell cannot read as a repository is refused by name: {r!r}")
    check(preflight("bash", ROOT, {}, runner=reply(0, "Linux\n")) is None,
          "control: a shell with python and a repository runs")
    # Row 322: a backslash-continued invocation is ONE command. Reading only its
    # first line ran `check_native_backend_lane.py \` (rc 2, a literal "\"
    # argument) and merged its two CI invocations, two profiles, into one.
    wf3 = (
        "jobs:\n"
        "  a:\n"
        "    steps:\n"
        "      - run: |\n"
        "          python scripts/lane.py \\\n"
        "            --profile one --log one.log\n"
        "          python scripts/lane.py \\\n"
        "            --profile two --log two.log\n"
        "          python scripts/plain.py --x\n"
    )
    got = invocations(wf3)
    check(got == ["python scripts/lane.py --profile one --log one.log",
                  "python scripts/lane.py --profile two --log two.log", "python scripts/plain.py --x"],
          f"a backslash-continued invocation is joined, and two of them stay two: {got}")
    check(not any(c.rstrip().endswith("\\") for c in live), "no live invocation ends in a continuation backslash")
    # Row 322: a step whose input a SKIPPED step writes cannot run here either.
    # `check_geometry_checkers.py --reconcile checker-report.json` read a report
    # only the skipped `cross_language_algorithms.py` writes, and read BOTH.
    sk = ["python scripts/algos.py --lang rust --checker-report report.json"]
    check(skipped_inputs("python scripts/geo.py --reconcile report.json", sk, lambda p: False) == ["report.json"],
          "a consumer of a skipped step's file, absent here, names it")
    check(skipped_inputs("python scripts/geo.py --reconcile report.json", sk, lambda p: True) == [],
          "the same file PRESENT here: the step runs")
    check(skipped_inputs("python scripts/geo.py --reconcile other.json", sk, lambda p: False) == [],
          "control: a file no skipped step names is not NOT RUN")
    check(skipped_inputs("python scripts/geo.py --lang rust", sk, lambda p: False) == [],
          "a shared flag or word is not a file")
    live_skipped = [c for c in live if calls_cargo(ROOT / "scripts" / script_of(c))]
    live_dep = sorted({script_of(c) for c in live
                       if c not in live_skipped and skipped_inputs(c, live_skipped, lambda p: False)})
    check(live_dep == ["check_geometry_checkers.py"], f"the live consumers of a skipped step's file: {live_dep}")
    # Row 322: on the Windows box `python3` is the Microsoft Store alias (rc 49)
    # while `python` is a real Python 3. Seven CI lines (macOS and ubuntu jobs)
    # call `python3`, and all seven pass under `python`.
    check(python3_works("bash", ROOT, {}, runner=reply(49, "")) is False,
          "a python3 that exits 49 (the Store alias) does not work")
    check(python3_works("bash", ROOT, {}, runner=reply(0, "")) is True, "control: a python3 that runs works")
    check(as_run("python3 scripts/a.py --x", False) == "python scripts/a.py --x",
          "a python3 line runs under python when python3 does not work")
    check(as_run("python3 scripts/a.py --x", True) == "python3 scripts/a.py --x", "a working python3 runs as written")
    check(as_run("python scripts/a.py", False) == "python scripts/a.py", "a python line is never rewritten")
    # Each run gives its steps their own TMPDIR and removes it on exit, even on error.
    with step_tmpdir() as tmp1:
        f1 = tmp1 / "probe.txt"
        f1.write_text("ok", encoding="utf-8", newline="")
        check(tmp1.is_dir() and tmp1.name.startswith("test-yml-tmp-") and f1.read_text(encoding="utf-8") == "ok",
              f"inside step_tmpdir(): directory exists and a written file is readable: {tmp1}")
    check(not tmp1.exists() and not f1.exists(),
          f"after step_tmpdir(): directory is gone, file included: {tmp1}")
    tmp_err = None
    try:
        with step_tmpdir() as tmp_err:
            (tmp_err / "err.txt").write_text("boom", encoding="utf-8", newline="")
            raise RuntimeError("boom")
    except RuntimeError:
        pass
    check(tmp_err is not None and not tmp_err.exists(),
          f"when step_tmpdir() body raises: directory is gone too: {tmp_err}")
    with step_tmpdir() as tmp_a, step_tmpdir() as tmp_b:
        check(tmp_a != tmp_b, f"two step_tmpdir() calls give two different directories: {tmp_a} vs {tmp_b}")
    arms = len(ran)  # counted as they run, never typed
    for f in failures:
        print(f"  FAIL: {f}")
    print(f"run_test_yml_steps --self-test: {arms} arm(s), {len(failures)} failure(s), {len(live)} live invocations")
    return 1 if failures else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--list", action="store_true", help="print the invocations and exit")
    ap.add_argument("--compare-ref", default="origin/main",
                    help="re-run failures on a clean worktree of this ref ('' to skip)")
    ap.add_argument("--cargo", action="store_true",
                    help="also run the scripts that call a bare cargo (needs CARGO_TARGET_DIR)")
    ap.add_argument("--timeout", type=int, default=None,
                    help="seconds per invocation (default 300; 1800 with --cargo)")
    ap.add_argument("--logs", type=Path, help="keep per-invocation logs here (default: a temp dir)")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    cmds = invocations(WORKFLOW.read_text(encoding="utf-8"))
    if args.list:
        print("\n".join(cmds))
        return 0
    refusal = cargo_refusal(dict(os.environ), args.cargo)
    if refusal:
        print(f"run_test_yml_steps: REFUSED: {refusal}", file=sys.stderr)
        return 2
    timeout = args.timeout if args.timeout is not None else (1800 if args.cargo else 300)
    todo, skipped = partition(cmds, lambda c: calls_cargo(ROOT / "scripts" / script_of(c)), args.cargo)
    produced = produced_files(WORKFLOW.read_text(encoding="utf-8"))
    env_only = [(c, ci_only_inputs(c, produced, lambda f: (ROOT / f).exists())) for c in todo]
    env_only = [(c, fs, "only a CI step writes") for c, fs in env_only if fs]
    # Row 322: a step reading what only a SKIPPED step writes is NOT RUN, never BOTH.
    dep_only = [(c, skipped_inputs(c, skipped, lambda f: (ROOT / f).exists())) for c in todo]
    env_only += [(c, fs, "only a skipped bare-cargo step writes") for c, fs in dep_only
                 if fs and c not in {c for c, _, _ in env_only}]
    todo = [c for c in todo if c not in {c for c, _, _ in env_only}]
    logs = args.logs or Path(tempfile.mkdtemp(prefix="test-yml-steps-"))
    logs.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    ref = args.compare_ref
    env.setdefault("RANGE", f"{ref}..HEAD" if ref else "origin/main..HEAD")
    # `check_pr_descriptions.py --open` reads GITHUB_REPOSITORY, which CI sets;
    # derive it from origin (the slug only) so a local run reads that step as
    # CI runs it, not as a missing variable (row 245).
    if "GITHUB_REPOSITORY" not in env:
        origin = subprocess.run(["git", "remote", "get-url", "origin"], cwd=ROOT,
                                capture_output=True, text=True, encoding="utf-8").stdout
        slug = repo_slug(origin)
        if slug:
            env["GITHUB_REPOSITORY"] = slug
    global BASH
    bash = resolve_bash(sys.platform, shutil.which, lambda p: Path(p).is_file())
    if bash is None:
        print("run_test_yml_steps: REFUSED: no bash CI would use: PATH's bash is the WSL launcher "
              "and no Git Bash was found beside git (row 322)", file=sys.stderr)
        return 2
    why = preflight(bash, ROOT, env)
    if why:
        print(f"run_test_yml_steps: REFUSED: {why} (row 322)", file=sys.stderr)
        return 2
    BASH = bash
    print(f"run_test_yml_steps: steps run under {BASH}")
    py3 = python3_works(BASH, ROOT, env)
    rewritten = [c for c in todo if as_run(c, py3) != c]
    if rewritten:
        print(f"run_test_yml_steps: `python3` in this shell is not a working Python 3 (on the Windows box, "
              f"the Microsoft Store alias); its {len(rewritten)} line(s) run under `python`: "
              + ", ".join(sorted({script_of(c) for c in rewritten})) + " (row 322)")
    print(f"run_test_yml_steps: {len(cmds)} distinct invocations; running {len(todo)}; "
          + (f"bare-cargo scripts INCLUDED (CARGO_TARGET_DIR={os.environ['CARGO_TARGET_DIR']})" if args.cargo else
             f"skipped {len(skipped)} that call a bare cargo: {', '.join(sorted({script_of(c) for c in skipped})) or 'none'}"))
    failed = []
    wt = None
    results = []
    with step_tmpdir() as tmp:
        env["TMPDIR"] = str(tmp)
        for i, cmd in enumerate(todo):
            rc = run(as_run(cmd, py3), ROOT, env, logs / f"here-{i:03d}.log", timeout)
            if rc != 0:
                failed.append((i, cmd, rc))
        try:
            if failed and ref:
                wt = Path(tempfile.mkdtemp(prefix="test-yml-ref-")) / "tree"
                subprocess.run(["git", "worktree", "add", "-q", "--detach", wt, ref], cwd=ROOT, check=True)
                if (ROOT / ".venv").is_dir():
                    (wt / ".venv").symlink_to(ROOT / ".venv")
            for i, cmd, rc in failed:
                rc_ref = run(as_run(cmd, py3), wt, env, logs / f"ref-{i:03d}.log", timeout) if wt else None
                results.append((classify(rc, rc_ref), cmd, rc, rc_ref, i))
        finally:
            if wt is not None:
                subprocess.run(["git", "worktree", "remove", "--force", wt], cwd=ROOT)
                shutil.rmtree(wt.parent, ignore_errors=True)
    mine = [r for r in results if r[0] in ("MINE", "FAIL")]
    for cmd, fs, why in env_only:
        print(f"  ENV  not run: reads {', '.join(fs)}, which {why}  {cmd}")
    for kind, cmd, rc, rc_ref, i in results:
        print(f"  {kind:4} rc={rc}/{rc_ref if rc_ref is not None else '-'}  {cmd}  [log here-{i:03d}.log]")
    print(f"run_test_yml_steps: ran {len(todo)}, ENV {len(env_only)} (not run), failed here {len(failed)}, "
          f"{'on both sides ' + str(len(results) - len(mine)) + ', ' if ref else ''}YOURS {len(mine)}; logs {logs}")
    print(footer(args.cargo, os.environ.get("CARGO_TARGET_DIR", "")))
    return 1 if mine else 0


if __name__ == "__main__":
    sys.exit(main())
