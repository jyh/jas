#!/usr/bin/env python3
"""A change that moves a rendering golden has its release note, or says why not.

WHY THIS EXISTS
---------------
`RELEASE_NOTES.md` promises an entry for every change to what a SAVED document
renders: the file opens, nothing errors, and the picture is different, so a
person cannot learn of it any other way. Between 2026-08-31 and 2026-12-19 no
entry was written, while some forty merged changes owed one, and one sentence on
the page had become false. Nothing asked. This asks.

WHAT IT ASKS ABOUT
------------------
The NET diff of the range, for files under `test_fixtures/`:

* any file changed, new or deleted in a corpus that says what is drawn:
  `paint/`, `svg_*/`, `text_bounds/`, `brush_overrides/`;
* a file that EXISTED and was changed or deleted in `svg/` or `expected/`. A new
  file there is most often one more fixture for something that already draws.

Measured over the 1,180 merges from 2026-09-01 to 2026-12-21, this asks at 37,
and more than half of those owed an entry.

THE VERDICTS, per file
----------------------
* `PASS(entry)`: `RELEASE_NOTES.md` has more entries (`## ` headings) at the end
  of the range than at its start, and one of them is new. A heading that was only
  reworded is no entry.
* `PASS(none)`: a commit in the range says, ON ITS OWN LINE,
  `Release-Note: none: <where>: <reason>`, where `<where>` is the file's path
  under `test_fixtures/`, or a folder there with its `/` (`expected/`).
* `FAIL`: anything else.

A range of zero commits is a FAIL: an empty scan is not a clean one.

WHAT IT DOES NOT COVER
----------------------
* It does not judge whether an entry or a reason is TRUE. It makes one exist
  where a reviewer reads it.
* One new entry covers every golden of the range. A pull request with two
  visible changes and one entry passes.
* A change to a painter that moves no golden is not seen: there is no file to ask
  about. That is a missing case in a corpus, and the corpus is where to add it.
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
NOTES = "RELEASE_NOTES.md"
FIXTURES = "test_fixtures/"
# Any change asks.
DRAWN = re.compile(r"^(paint|svg_[a-z0-9_]+|text_bounds|brush_overrides)/")
# A change to what was there asks.
READ = re.compile(r"^(svg|expected)/")
TRAILER = re.compile(r"^Release-Note:[ \t]*none[ \t]*:[ \t]*([^:\s]+)[ \t]*:[ \t]*(\S.*)$", re.M)


def self_id() -> str:
    try:
        return hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest()[:16]
    except OSError:
        return "unreadable"


def git(repo: pathlib.Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True,
                          encoding="utf-8", check=True).stdout


def entries(repo: pathlib.Path, rev: str) -> list[str]:
    """The headings of the page at `rev`; none where there is no page."""
    try:
        text = git(repo, "show", f"{rev}:{NOTES}")
    except subprocess.CalledProcessError:
        return []
    return [line[3:].strip() for line in text.splitlines() if line.startswith("## ")]


def asked_about(status: str, path: str) -> str | None:
    """The path under test_fixtures/ if this change is asked about, else None."""
    if not path.startswith(FIXTURES):
        return None
    rel = path[len(FIXTURES):]
    if DRAWN.match(rel) or (READ.match(rel) and status != "A"):
        return rel
    return None


def covers(where: str, rel: str) -> bool:
    return rel.startswith(where) if where.endswith("/") else rel == where


def check(repo: pathlib.Path, rev_range: str) -> tuple[bool, list[str]]:
    """(ok, report lines) for `rev_range` of the form A..B."""
    head = f"check_release_note [{self_id()}] {rev_range}:"
    if ".." not in rev_range or "..." in rev_range:
        return False, [f"{head} FAIL -- the range must be A..B"]
    a, b = rev_range.split("..", 1)
    b = b or "HEAD"
    n_commits = int(git(repo, "rev-list", "--count", rev_range).strip())
    if n_commits == 0:
        return False, [f"{head} FAIL -- the range names 0 commit(s); an empty scan is not a clean one"]

    goldens = []
    for row in git(repo, "diff", "--name-status", "--no-renames", a, b).splitlines():
        status, _, path = row.partition("\t")
        rel = asked_about(status[:1], path)
        if rel is not None:
            goldens.append(rel)

    before, after = entries(repo, a), entries(repo, b)
    fresh = [h for h in after if h not in before] if len(after) > len(before) else []
    said = TRAILER.findall(git(repo, "log", "--format=%B", rev_range))

    lines, ok = [], True
    for rel in sorted(goldens):
        why = next((reason.strip() for where, reason in said if covers(where, rel)), None)
        if fresh:
            verdict = f"PASS(entry: {fresh[0]})"
        elif why is not None:
            verdict = f"PASS(none: {why})"
        else:
            verdict = "FAIL(no new entry and no Release-Note line)"
            ok = False
        lines.append(f"  GOLDEN {rel} {verdict}")
    summary = (f"{head} {'OK' if ok else 'FAIL'} -- {len(goldens)} rendering golden(s) changed "
               f"in {n_commits} commit(s)")
    if not ok:
        lines.append(f"  Does a saved document look otherwise after this? Then add an entry to {NOTES}. If not, "
                     "say why in a commit, on its own line: "
                     "Release-Note: none: <path or folder/ under test_fixtures/>: <reason>")
    return ok, [summary, *lines]


# ---------------------------------------------------------------------------
# --self-test: every arm builds a scratch repository and drives one shape.
# ---------------------------------------------------------------------------
PAGE = "# Release notes\n\n## 2026-01-02 - an old one (every app)\n\ntext\n"
NEW = PAGE.replace("## 2026-01-02", "## 2026-01-03 - a new one\n\ntext\n\n## 2026-01-02")
PAINT = "test_fixtures/paint/strokes.json"
SVG = "test_fixtures/svg/rect.svg"
WANT = "test_fixtures/expected/rect.json"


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
    _write(r, NOTES, PAGE)
    for f in (PAINT, SVG, WANT, "test_fixtures/svg_masks/open.json", "test_fixtures/gestures/drag.json"):
        _write(r, f, "1\n")
    _commit(r, "base")
    return r


def _arms() -> list:
    def change(*files, msg="change", notes=None):
        def build(r):
            for f in files:
                _write(r, f, "2\n")
            if notes is not None:
                _write(r, NOTES, notes)
            _commit(r, msg)
        return build

    def then(*builds):
        def build(r):
            for b in builds:
                b(r)
        return build

    def drop(f):
        def build(r):
            (r / f).unlink()
            _commit(r, "drop")
        return build

    none = "why\n\nRelease-Note: none: "
    return [
        ("an empty range is a FAIL, never an empty pass", lambda r: None, False, "0 commit(s)"),
        ("a range that moves no golden is OK and says how much it read",
         change("README.md"), True, "0 rendering golden(s) changed in 1 commit(s)"),
        ("a painting case changed with no word: FAIL, by name",
         change(PAINT), False, "paint/strokes.json FAIL"),
        ("a NEW painting case asks too",
         change("test_fixtures/paint/faded.json"), False, "paint/faded.json FAIL"),
        ("a corpus named svg_something asks",
         change("test_fixtures/svg_masks/open.json"), False, "svg_masks/open.json FAIL"),
        ("the text boxes ask", change("test_fixtures/text_bounds/w.json"), False, "text_bounds/w.json FAIL"),
        ("the brush overrides ask", change("test_fixtures/brush_overrides/e.json"), False, "brush_overrides/e.json FAIL"),
        ("a fixture that was there and changed asks", change(SVG), False, "svg/rect.svg FAIL"),
        ("a parse golden that changed asks", change(WANT), False, "expected/rect.json FAIL"),
        ("a new fixture and its new golden do not ask",
         change("test_fixtures/svg/new.svg", "test_fixtures/expected/new.json"), True, "0 rendering golden(s)"),
        ("a deleted golden asks", drop(WANT), False, "expected/rect.json FAIL"),
        ("a gesture's fixture does not ask",
         change("test_fixtures/gestures/drag.json"), True, "0 rendering golden(s)"),
        ("a folder of that name outside test_fixtures does not ask",
         change("docs/paint/strokes.json"), True, "0 rendering golden(s)"),
        ("a golden and a new entry: PASS, the entry named",
         change(PAINT, notes=NEW), True, "paint/strokes.json PASS(entry: 2026-01-03 - a new one)"),
        ("an entry only reworded is no entry",
         change(PAINT, notes=PAGE.replace("an old one", "an older one")), False, "paint/strokes.json FAIL"),
        ("words added under an old entry are no entry",
         change(PAINT, notes=PAGE + "more\n"), False, "paint/strokes.json FAIL"),
        ("an old entry said twice is no entry",
         change(PAINT, notes=PAGE + PAGE), False, "paint/strokes.json FAIL"),
        ("a file named with a reason: PASS, the reason printed",
         change(PAINT, msg=none + "paint/strokes.json: one more case"), True,
         "paint/strokes.json PASS(none: one more case)"),
        ("a folder named with its slash covers what is in it",
         change(SVG, WANT, msg=none + "expected/: a field was added\nRelease-Note: none: svg/: the same"), True,
         "expected/rect.json PASS(none: a field was added)"),
        ("a folder with no slash covers nothing",
         change(PAINT, msg=none + "paint: x"), False, "paint/strokes.json FAIL"),
        ("a line about one golden does not cover another",
         change(PAINT, WANT, msg=none + "paint/strokes.json: x"), False, "expected/rect.json FAIL"),
        ("an empty reason is no reason",
         change(PAINT, msg=none + "paint/strokes.json:"), False, "paint/strokes.json FAIL"),
        ("the words inside a sentence do not count",
         change(PAINT, msg="see Release-Note: none: paint/strokes.json: x for the form"), False,
         "paint/strokes.json FAIL"),
        ("a line in an earlier commit of the range counts",
         then(change(PAINT, msg=none + "paint/strokes.json: x"), change("README.md")), True,
         "paint/strokes.json PASS(none: x)"),
        ("a golden moved and moved back has not moved",
         then(change(PAINT), lambda r: (_write(r, PAINT, "1\n"), _commit(r, "back"))), True,
         "0 rendering golden(s) changed in 2 commit(s)"),
    ]


def _run_arm(arm) -> str | None:
    """None if the arm holds, else what it read."""
    label, build, want_ok, want_text = arm
    with tempfile.TemporaryDirectory() as t:
        try:
            r = _repo(pathlib.Path(t))
            base = git(r, "rev-parse", "HEAD").strip()
            build(r)
            ok, lines = check(r, f"{base}..HEAD")
        except Exception as e:  # an arm that crashes is a failed arm, never a pass
            ok, lines = None, [f"CRASH {type(e).__name__}: {e}"]
    text = "\n".join(lines)
    if ok is want_ok and want_text in text:
        return None
    return (f"SELF-TEST FAIL: {label}\n  want ok={want_ok} containing {want_text!r}\n"
            f"  got  ok={ok}:\n    " + text.replace("\n", "\n    "))


def _console_arm() -> str | None:
    """The report of an entry with a letter the console has not is still printed."""
    code = ("import sys; sys.path.insert(0, sys.argv[1]); import check_release_note as c; "
            "c.speak_plainly(); print('PASS(entry: a \\u2014 dash)')")
    env = {**os.environ, "PYTHONIOENCODING": "ascii", "PYTHONDONTWRITEBYTECODE": "1"}
    p = subprocess.run([sys.executable, "-c", code, pathlib.Path(__file__).resolve().parent],
                       capture_output=True, text=True, encoding="utf-8", env=env)
    if p.returncode == 0 and "PASS(entry: a \\u2014 dash)" in p.stdout:
        return None
    return f"SELF-TEST FAIL: a letter the console has not\n  rc={p.returncode} {p.stdout!r} {p.stderr[-200:]!r}"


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
        got = [*pool.map(_run_arm, arms), _console_arm()]
    failed = [g for g in got if g is not None]
    for g in failed:
        print(g)
    print(f"check_release_note --self-test [{self_id()}]: {len(got)} arm(s) executed, "
          f"{len(arms) + 1} declared, {len(failed)} failed")
    return 1 if failed or len(got) != len(arms) + 1 else 0


def speak_plainly() -> None:
    """A heading holds a dash that some consoles have not (cp1252 on Windows has
    fewer letters than the page): print what can be, and never die of the rest."""
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(errors="backslashreplace")


def main(argv: list[str]) -> int:
    speak_plainly()
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--range", help="A..B: the PR's own delta, e.g. $(git merge-base origin/main HEAD)..HEAD")
    g.add_argument("--self-test", action="store_true")
    a = ap.parse_args(argv)
    if a.self_test:
        return self_test()
    ok, lines = check(ROOT, a.range)
    for line in lines:
        print(line)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
