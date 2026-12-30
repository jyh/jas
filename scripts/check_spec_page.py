#!/usr/bin/env python3
"""A pull request that changes the program changes its page in specification/, or says why not.

WHY THIS EXISTS
---------------
`specification/` says what jas does, and where another text disagrees it is
right. It stays right only if a change to the program brings its page along.
Nobody sees a page that was forgotten: the program works, the tests are green,
and the page is wrong from that day on. This asks, once for each pull request.

WHAT IT ASKS ABOUT
------------------
The NET diff of the range. The program is:

* `jas_dioxus/src/` and `JasSwift/Sources/`, the two apps;
* `workspace/`, the YAML they read, but not `workspace/tests/` and not
  `workspace/workspace.json`, which is made from the YAML;
* `assets/`.

If any of it changed, a file in `specification/` has to have changed as well.

THE ANSWER INSTEAD OF A PAGE
----------------------------
Many changes leave what jas does as it was. Then the description of the pull
request says so ON A LINE OF ITS OWN, with the reason:

    spec: nothing to say: the function only moved to another file

WHAT IT DOES NOT COVER
----------------------
* It does not judge whether the page says the right thing, whether it is the
  right page, or whether the reason is true. It makes a reviewer see one of them.
* A change to the frozen ports, the tests and the tools is not asked about.

It reports. It is not one of the checks that a merge waits for.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import pathlib
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAGES = "specification/"
PROGRAM = ("jas_dioxus/src/", "JasSwift/Sources/", "workspace/", "assets/")
NOT_PROGRAM = ("workspace/tests/", "workspace/workspace.json")
ANSWER = re.compile(r"^[ \t]*spec:[ \t]*nothing to say\b[ \t]*[:,.;\u2013\u2014-]*[ \t]*(.*)$", re.I | re.M)
COMMENT = re.compile(r"<!--.*?-->", re.S)
SHOWN = 10


def self_id() -> str:
    try:
        return hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest()[:16]
    except OSError:
        return "unreadable"


def git(repo: pathlib.Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True,
                          encoding="utf-8", check=True).stdout


def is_program(path: str) -> bool:
    return path.startswith(PROGRAM) and not path.startswith(NOT_PROGRAM)


def answer(description: str) -> tuple[bool, str]:
    """(the line is there, its reason). A reason is at least one word."""
    found = ANSWER.findall(COMMENT.sub("", description.replace("\r\n", "\n")))
    reasons = [r.strip() for r in found if re.search(r"[^\W_]{2}", r)]
    return bool(found), reasons[0] if reasons else ""


def check(repo: pathlib.Path, rev_range: str, description: str) -> tuple[bool, list[str]]:
    """(ok, report lines) for `rev_range` of the form A..B."""
    head = f"check_spec_page [{self_id()}] {rev_range}:"
    if ".." not in rev_range or "..." in rev_range or rev_range.startswith(".."):
        return False, [f"{head} FAIL -- the range must be A..B"]
    a, b = rev_range.split("..", 1)
    b = b or "HEAD"
    n_commits = int(git(repo, "rev-list", "--count", rev_range).strip())
    if n_commits == 0:
        return False, [f"{head} FAIL -- the range names 0 commit(s); an empty scan is not a clean one"]
    changed = git(repo, "-c", "core.quotePath=false", "diff", "--name-only", "--no-renames", a, b).splitlines()
    program = [p for p in changed if is_program(p)]
    pages = [p for p in changed if p.startswith(PAGES)]
    count = f"{len(program)} program file(s) and {len(pages)} page(s) changed in {n_commits} commit(s)"
    if not program:
        return True, [f"{head} OK -- the program is as it was: {count}"]
    if pages:
        return True, [f"{head} OK -- {count}", *(f"  PAGE {p}" for p in pages)]
    there, reason = answer(description)
    if reason:
        return True, [f"{head} OK -- {count}, and the description says why: {reason}"]
    lines = [f"{head} FAIL -- {count}"]
    lines += [f"  PROGRAM {p}" for p in program[:SHOWN]]
    if len(program) > SHOWN:
        lines.append(f"  ... and {len(program) - SHOWN} more")
    if there:
        lines.append("  The description says `spec: nothing to say` without a reason. Give one on the same line.")
    lines.append(f"  Does jas do something else after this? Then change the page in {PAGES} that says so "
                 f"({PAGES}README.md lists them). If not, write in the description, on a line of its own: "
                 "spec: nothing to say: <why>")
    return False, lines


# ---------------------------------------------------------------------------
# --self-test: every arm builds a scratch repository and drives one shape.
# ---------------------------------------------------------------------------
RUST = "jas_dioxus/src/tools/pen.rs"
SWIFT = "JasSwift/Sources/Tools/Pen.swift"
YAML = "workspace/tools/pen.yaml"
PAGE = "specification/TOOLS_DRAWING.md"
MADE = "workspace/workspace.json"
SAID = "Words.\n\nspec: nothing to say: the function only moved\n"


def _write(r: pathlib.Path, rel: str, text: str) -> None:
    p = r / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8", newline="\n")


def _commit(r: pathlib.Path, msg: str) -> None:
    git(r, "add", "-A")
    git(r, "commit", "-q", "--allow-empty", "-m", msg)


def _repo(tmp: pathlib.Path) -> pathlib.Path:
    r = tmp / "r"
    r.mkdir()
    git(r, "init", "-q", "-b", "main")
    git(r, "config", "user.email", "t@example.invalid")
    git(r, "config", "user.name", "t")
    git(r, "config", "commit.gpgsign", "false")
    for f in (RUST, SWIFT, YAML, PAGE, MADE, "assets/icon.svg", "workspace/tests/a.yaml", "README.md"):
        _write(r, f, "1\n")
    _commit(r, "base")
    return r


def _arms() -> list:
    def change(*files, text="2\n"):
        def build(r):
            for f in files:
                _write(r, f, text)
            _commit(r, "change")
        return build

    def drop(f):
        def build(r):
            (r / f).unlink()
            _commit(r, "drop")
        return build

    def back(r):
        change(RUST)(r)
        change(RUST, text="1\n")(r)

    def move(r):
        git(r, "mv", RUST, "jas_dioxus/src/tools/quill.rs")
        _commit(r, "move")

    return [
        ("an empty range is a FAIL, never an empty pass", lambda r: None, "", False, "0 commit(s)"),
        ("nothing of the program: OK, and it says how much it read",
         change("README.md"), "", True, "0 program file(s) and 0 page(s) changed in 1 commit(s)"),
        ("the Rust app and no page: FAIL, by name", change(RUST), "", False, f"PROGRAM {RUST}"),
        ("the Mac app and no page: FAIL", change(SWIFT), "", False, f"PROGRAM {SWIFT}"),
        ("the YAML and no page: FAIL", change(YAML), "", False, f"PROGRAM {YAML}"),
        ("an asset and no page: FAIL", change("assets/icon.svg"), "", False, "PROGRAM assets/icon.svg"),
        ("a deleted source file asks", drop(RUST), "", False, f"PROGRAM {RUST}"),
        ("a moved source file asks", move, "", False, "2 program file(s)"),
        ("a new source file asks", change("jas_dioxus/src/new.rs"), "", False, "PROGRAM jas_dioxus/src/new.rs"),
        ("the YAML's own tests do not ask", change("workspace/tests/a.yaml"), "", True, "0 program file(s)"),
        ("the made workspace.json does not ask", change(MADE), "", True, "0 program file(s)"),
        ("a folder that only begins alike does not ask", change("jas_dioxus/src2/a.rs"), "", True, "0 program file(s)"),
        ("a change that was taken back is no change", back, "", True, "0 program file(s) and 0 page(s) changed in 2"),
        ("the program and a page: OK, the page named", change(RUST, PAGE), "", True, f"PAGE {PAGE}"),
        ("a page alone: OK", change(PAGE), "", True, "0 program file(s) and 1 page(s)"),
        ("an old page is not a page", change(RUST, "TOOLS.md", "transcripts/PEN_TOOL.md"), "", False, "0 page(s)"),
        ("the answer with its reason: OK, the reason printed", change(RUST), SAID, True, "why: the function only moved"),
        ("the answer in capitals, with a comma and Windows line ends", change(RUST),
         "Words.\r\nSpec: Nothing to say, only a comment\r\n", True, "why: only a comment"),
        ("the answer without a reason: FAIL, and it says so", change(RUST), "spec: nothing to say\n", False,
         "without a reason"),
        ("a reason of signs is no reason", change(RUST), "spec: nothing to say: ...\n", False, "without a reason"),
        ("the reason on the next line is not taken", change(RUST), "spec: nothing to say:\nit moved\n", False,
         "without a reason"),
        ("the words inside a sentence do not count", change(RUST), "One may write spec: nothing to say: x y\n", False,
         f"PROGRAM {RUST}"),
        ("the words in a hidden comment do not count", change(RUST), "<!--\nspec: nothing to say: it moved\n-->", False,
         f"PROGRAM {RUST}"),
        ("many files are counted and not all listed", change(*(f"jas_dioxus/src/f{i}.rs" for i in range(13))), "", False,
         "... and 3 more"),
        ("a range without its start: FAIL", change(PAGE), "", False, "the range must be A..B", "..HEAD"),
        ("a range of three dots: FAIL", change(PAGE), "", False, "the range must be A..B", "HEAD~1...HEAD"),
    ]


def _run_arm(arm) -> str | None:
    """None if the arm holds, else what it read."""
    label, build, description, want_ok, want_text, *rev_range = arm
    with tempfile.TemporaryDirectory() as t:
        try:
            r = _repo(pathlib.Path(t))
            base = git(r, "rev-parse", "HEAD").strip()
            build(r)
            ok, lines = check(r, rev_range[0] if rev_range else f"{base}..HEAD", description)
        except Exception as e:  # an arm that crashes is a failed arm, never a pass
            ok, lines = None, [f"CRASH {type(e).__name__}: {e}"]
    text = "\n".join(lines)
    if ok is want_ok and want_text in text:
        return None
    return (f"SELF-TEST FAIL: {label}\n  want ok={want_ok} containing {want_text!r}\n"
            f"  got  ok={ok}:\n    " + text.replace("\n", "\n    "))


# ---------------------------------------------------------------- the self-test's git environment
# git hands a hook GIT_* variables: every commit hook gets GIT_INDEX_FILE (an absolute path under `git commit -a` and in
# a linked worktree), and in a linked worktree GIT_DIR as well; any caller can export either. A `git init`, `add`,
# `commit` or `config` that inherits them acts on THAT repository or index, whatever directory it was pointed at. So the
# self-test runs with every GIT_* variable dropped except the identity ones, and proves the drop on a victim: a scratch
# repository is planted in GIT_DIR and GIT_INDEX_FILE before the drop and must be byte-identical after the body. The
# victim's own build is proven the same way: an OUTER repository, written by hand (no git call, so no guard of its own), is
# planted in GIT_DIR first and must be byte-identical too, so that deleting the build's guard (env=clean) writes it and reds
# the self-test, with no caller of CI's own. GIT_INDEX_FILE is planted beside it only to shadow the caller's index. The
# functions under test are not changed: outside the self-test a caller's GIT_DIR is honoured as before. LIMIT: the
# victim proves the drop for git calls that read `os.environ` while the body runs. An environment copied at import, or
# bound as a default argument, is outside it: a git call handed one acts on the caller's GIT_DIR, the victim stays
# byte-identical, and the self-test can stay green. (This block is the same text in every script that carries it.)
_GIT_IDENTITY = ("GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_AUTHOR_DATE",
                 "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "GIT_COMMITTER_DATE")


def _git_free_self_test(body):
    """Run `body()` (a self-test) with no caller GIT_* variable but the identity ones; red if the planted victim changed."""
    import hashlib
    import os
    import shutil
    import subprocess
    import tempfile

    def digest(top):
        h = hashlib.sha256()
        for d, dirs, files in os.walk(top):
            dirs.sort()
            for f in sorted(files):
                p = os.path.join(d, f)
                h.update(os.path.relpath(p, top).replace(os.sep, "/").encode("utf-8", "surrogateescape") + b"\0")
                with open(p, "rb") as fh:
                    h.update(hashlib.sha256(fh.read()).digest())
        return h.hexdigest()

    clean = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") or k in _GIT_IDENTITY}
    saved = {k: v for k, v in os.environ.items() if k.startswith("GIT_")}
    tmp = tempfile.mkdtemp(prefix="selftest-victim-")
    try:
        outer = os.path.join(tmp, "outer")
        os.makedirs(os.path.join(outer, ".git", "objects"))
        os.makedirs(os.path.join(outer, ".git", "refs", "heads"))
        with open(os.path.join(outer, ".git", "HEAD"), "w", encoding="utf-8", newline="") as fh:
            fh.write("ref: refs/heads/main\n")
        outer_before = digest(outer)
        os.environ["GIT_DIR"] = os.path.join(outer, ".git")
        os.environ["GIT_INDEX_FILE"] = os.path.join(outer, ".git", "index")
        victim = os.path.join(tmp, "victim")
        os.makedirs(victim)
        with open(os.path.join(victim, "precious.txt"), "w", encoding="utf-8", newline="") as fh:
            fh.write("the victim's one file\n")
        g = ["git", "-C", victim, "-c", "user.name=victim", "-c", "user.email=victim@example.invalid",
             "-c", "commit.gpgsign=false"]
        for a in (["init", "-q"], ["add", "-A"], ["commit", "-q", "-m", "the victim's only commit"]):
            r = subprocess.run(g + a, env=clean, capture_output=True)
            if r.returncode != 0:
                print("SELF-TEST FAIL: the victim repository could not be built (git " + a[0] + " rc "
                      + str(r.returncode) + "), so the self-test's git environment is unproven")
                return 1
        before = digest(victim)
        os.environ["GIT_DIR"] = os.path.join(victim, ".git")
        os.environ["GIT_INDEX_FILE"] = os.path.join(victim, ".git", "index")
        dropped = [k for k in os.environ if k.startswith("GIT_") and k not in _GIT_IDENTITY]
        for k in dropped:
            del os.environ[k]
        print("self-test git environment: " + str(len(dropped)) + " GIT_* variable(s) dropped, a victim's GIT_DIR and "
              "GIT_INDEX_FILE among them; the victim is compared after the body", flush=True)
        changed = True
        try:
            rc = body()
        finally:
            changed = digest(victim) != before
            wrote_outer = digest(outer) != outer_before
            for k in [k for k in os.environ if k.startswith("GIT_")]:
                del os.environ[k]
            os.environ.update(saved)
            if changed:
                print("SELF-TEST FAIL: the self-test WROTE to the repository GIT_DIR named (the planted victim is not "
                      "byte-identical after the body): a git call of the self-test inherited the caller's GIT_* variables",
                      flush=True)
            if wrote_outer:
                print("SELF-TEST FAIL: the self-test WROTE to the OUTER repository planted before the victim's build "
                      "(not byte-identical after the body): a git call of the victim's build inherited the caller's "
                      "GIT_* variables", flush=True)
        return (rc or 1) if changed or wrote_outer else rc
    finally:
        for k in [k for k in os.environ if k.startswith("GIT_")]:
            del os.environ[k]
        os.environ.update(saved)
        shutil.rmtree(tmp, ignore_errors=True)


def self_test() -> int:
    return _git_free_self_test(_self_test_inner)


def _self_test_inner() -> int:
    arms = _arms()
    # Each arm has a repository of its own, so they run side by side.
    with ThreadPoolExecutor(max_workers=4) as pool:
        got = [*pool.map(_run_arm, arms)]
    failed = [g for g in got if g is not None]
    for g in failed:
        print(g)
    print(f"check_spec_page --self-test [{self_id()}]: {len(got)} arm(s) executed, {len(failed)} failed")
    return 1 if failed or not got else 0


def main(argv: list[str]) -> int:
    # A description may hold letters that a console has not: print what can be.
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(errors="backslashreplace")
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--range", help="A..B: the pull request's own delta")
    g.add_argument("--self-test", action="store_true")
    ap.add_argument("--description-env", metavar="NAME", help="the environment variable that holds the description")
    a = ap.parse_args(argv)
    if a.self_test:
        return self_test()
    ok, lines = check(ROOT, a.range, os.environ.get(a.description_env, "") if a.description_env else "")
    for line in lines:
        print(line)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
