#!/usr/bin/env python3
"""A frozen baseline changes only with the spec, never on its own.

WHY THIS EXISTS
---------------
`docs/TESTING.md` section 2 rules that a PR which changes a frozen baseline
must also change the spec item that baseline renders, "and a tool must enforce
this". This is that tool. Without it a baseline is re-frozen whenever a run
disagrees with it, and a comparison that is re-frozen on disagreement compares
nothing: the baseline becomes a record of the last build, not of the spec.

WHAT A BASELINE IS, AND WHICH SPEC IT RENDERS
---------------------------------------------
A baseline is any file under `<anything>/e2e_baselines/<item>/`. The item maps
to its spec through the INPUT SCRIPT whose `item` field names it
(`test_fixtures/input_scripts/*.json`, `docs/TESTING.md` section 6): the
script's `spec` field is the spec file. A baseline whose item no script names
is REFUSED BY NAME, never passed: an unmapped baseline is one whose spec this
gate cannot see, and a silent pass there would be the hole it exists to close.

THE VERDICTS, per item whose baseline files the range changes
-------------------------------------------------------------
* `PASS(spec)`: the script's spec file also changed in the range.
* `PASS(declared)`: a commit in the range carries, ON ITS OWN LINE, the
  trailer `Baseline-Refreeze: <item>: <reason>` with a non-empty reason.
  The spec is not the only legitimate cause of a new baseline. On 2026-10-10
  `selection.drag` was re-frozen because the app had been WRONG (the engine
  started with a brown fill the spec never asked for) and because the box's
  desktop moved the window by 8 device pixels. Neither is a spec change. The
  trailer makes such a re-freeze a named, reviewable act in the history, which
  is the difference between "changed with a reason" and "changed on its own".
* `PASS(first-freeze)`: every file of the item is NEW in the range and the item
  maps to a script. A new baseline adds a check; it does not move one.
* `FAIL`: anything else, including a baseline DELETED with no spec change or
  declaration (deleting a baseline drops a check as silently as moving it).

The range is compared by its NET diff (`git diff A B`): a spec edited and
reverted inside the range has not changed, and a baseline moved and moved back
has not moved.

FAILING CLOSED
--------------
A range of zero commits REDS. A range with commits that touches no baseline is
OK and says how many commits it read, so "nothing to check" is never printed
in the same words as "checked".

WHAT IT DOES NOT COVER
----------------------
* It does not judge whether a declared reason is TRUE. It makes the reason
  exist where a reviewer reads it; the review is the reviewer's.
* It does not compare pixels or decide a tolerance (`docs/TESTING.md` leaves
  the tolerance unruled).
* It sees only baselines under an `e2e_baselines/` directory. A baseline kept
  anywhere else is outside it, and the first such directory must be added here.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPTS_DIR = "test_fixtures/input_scripts"
BASELINE_SEGMENT = "e2e_baselines"
TRAILER = re.compile(r"^Baseline-Refreeze:[ \t]*([^:\s]+)[ \t]*:[ \t]*(\S.*)$", re.M)


def self_id() -> str:
    try:
        return hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest()[:16]
    except OSError:
        return "unreadable"


def git(repo: pathlib.Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True,
                          encoding="utf-8", check=True).stdout


def baseline_item(path: str) -> str | None:
    """The item a path is a baseline of, or None. `a/e2e_baselines/<item>/f`."""
    parts = path.split("/")
    for i, p in enumerate(parts[:-2]):
        if p == BASELINE_SEGMENT:
            return parts[i + 1]
    return None


def script_specs(repo: pathlib.Path, rev: str) -> dict[str, str]:
    """item -> spec path, from every input script at `rev`."""
    out: dict[str, str] = {}
    try:
        names = git(repo, "ls-tree", "--name-only", f"{rev}:{SCRIPTS_DIR}").split()
    except subprocess.CalledProcessError:
        return out
    for n in names:
        if not n.endswith(".json"):
            continue
        try:
            d = json.loads(git(repo, "show", f"{rev}:{SCRIPTS_DIR}/{n}"))
        except (subprocess.CalledProcessError, json.JSONDecodeError):
            continue
        if isinstance(d, dict) and isinstance(d.get("item"), str) and isinstance(d.get("spec"), str):
            out.setdefault(d["item"], d["spec"])
    return out


def check(repo: pathlib.Path, rev_range: str) -> tuple[bool, list[str]]:
    """(ok, report lines) for `rev_range` of the form A..B."""
    head = f"check_baseline_spec_change [{self_id()}] {rev_range}:"
    if ".." not in rev_range or "..." in rev_range:
        return False, [f"{head} FAIL -- the range must be A..B"]
    a, b = rev_range.split("..", 1)
    b = b or "HEAD"
    n_commits = int(git(repo, "rev-list", "--count", rev_range).strip())
    if n_commits == 0:
        return False, [f"{head} FAIL -- the range names 0 commit(s); an empty scan is not a clean one"]

    # The NET change, A against B: what the PR lands.
    status: dict[str, str] = {}
    for row in git(repo, "diff", "--name-status", "--no-renames", a, b).splitlines():
        st, _, path = row.partition("\t")
        status[path] = st[:1]
    touched: dict[str, list[str]] = {}
    for path, st in status.items():
        item = baseline_item(path)
        if item is not None:
            touched.setdefault(item, []).append(st)

    declared: dict[str, str] = {}
    for m in TRAILER.finditer(git(repo, "log", "--format=%B", rev_range)):
        declared.setdefault(m.group(1), m.group(2).strip())

    specs = script_specs(repo, b)
    for item, spec in script_specs(repo, a).items():
        specs.setdefault(item, spec)

    lines, ok = [], True
    for item in sorted(touched):
        sts = touched[item]
        spec = specs.get(item)
        if spec is None:
            verdict = f"FAIL(no input script in {SCRIPTS_DIR} names item '{item}')"
        elif all(s == "A" for s in sts) and not _baseline_existed(repo, a, item):
            verdict = "PASS(first-freeze)"
        elif spec in status:
            verdict = "PASS(spec)"
        elif item in declared:
            verdict = f"PASS(declared: {declared[item]})"
        else:
            verdict = f"FAIL(changed with no change to {spec} and no Baseline-Refreeze)"
        ok = ok and verdict.startswith("PASS")
        lines.append(f"  BASELINE {item} {verdict} [{len(sts)} file(s)]")
    summary = (f"{head} {'OK' if ok else 'FAIL'} -- {len(touched)} baseline item(s) changed "
               f"in {n_commits} commit(s)")
    if not ok:
        lines.append("  A baseline changes only with the spec (docs/TESTING.md section 2): change the spec item it "
                     "renders, or declare why in a commit, on its own line: "
                     "Baseline-Refreeze: <item>: <reason>")
    return ok, [summary, *lines]


def _baseline_existed(repo: pathlib.Path, rev: str, item: str) -> bool:
    paths = git(repo, "ls-tree", "-r", "--name-only", rev).splitlines()
    return any(baseline_item(p) == item for p in paths)


# ---------------------------------------------------------------------------
# --self-test: every arm builds a scratch repository and drives one shape.
# ---------------------------------------------------------------------------
SPEC = "workspace/tools/selection.yaml"
SCRIPT = {"item": "selection.drag", "spec": SPEC, "steps": [{"read": "document"}]}
BASE = "prototypes/sb_winui/e2e_baselines/selection.drag/baseline.json"


def _repo(tmp: pathlib.Path) -> pathlib.Path:
    r = tmp / "r"
    r.mkdir()
    git(r, "init", "-q", "-b", "main")
    git(r, "config", "user.email", "t@example.invalid")
    git(r, "config", "user.name", "t")
    _write(r, f"{SCRIPTS_DIR}/selection.drag.json", json.dumps(SCRIPT))
    _write(r, SPEC, "spec: 1\n")
    _write(r, BASE, '{"frame_hash": "a"}\n')
    # A second mapped item, present at the base, for the two-item arm.
    _write(r, f"{SCRIPTS_DIR}/s.lasso.json", json.dumps({"item": "s.lasso", "spec": "workspace/x.yaml"}))
    _write(r, "p/e2e_baselines/s.lasso/baseline.json", "{}\n")
    _commit(r, "base")
    return r


def _write(r: pathlib.Path, rel: str, text: str) -> None:
    p = r / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8", newline="\n")


def _commit(r: pathlib.Path, msg: str) -> None:
    git(r, "add", "-A")
    git(r, "commit", "-q", "--allow-empty", "-m", msg)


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
    arms = []

    def arm(label, build, want_ok, want_text):
        arms.append((label, build, want_ok, want_text))

    arm("an empty range REDS, never an empty pass",
        lambda r: None, False, "0 commit(s)")
    arm("a range touching no baseline is OK and counts what it read",
        lambda r: (_write(r, "README.md", "x\n"), _commit(r, "doc")), True,
        "0 baseline item(s) changed in 1 commit(s)")
    arm("baseline + its spec changed: PASS(spec)",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'), _write(r, SPEC, "spec: 2\n"),
                   _commit(r, "both")), True, "selection.drag PASS(spec)")
    arm("baseline changed alone: FAIL, naming the item and its spec",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'), _commit(r, "refreeze")), False,
        f"selection.drag FAIL(changed with no change to {SPEC} and no Baseline-Refreeze)")
    arm("a declared refreeze with a reason: PASS(declared), reason printed",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'),
                   _commit(r, "refreeze\n\nBaseline-Refreeze: selection.drag: the engine now starts white")),
        True, "selection.drag PASS(declared: the engine now starts white)")
    arm("a declaration naming ANOTHER item does not cover this one",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'),
                   _commit(r, "refreeze\n\nBaseline-Refreeze: selection.marquee: x")),
        False, "selection.drag FAIL")
    arm("a declaration with an empty reason is not a declaration",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'),
                   _commit(r, "refreeze\n\nBaseline-Refreeze: selection.drag:")),
        False, "selection.drag FAIL")
    arm("the trailer inside prose, not on its own line, does not count",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'),
                   _commit(r, "see Baseline-Refreeze: selection.drag: x for the form")),
        False, "selection.drag FAIL")
    arm("a first freeze of a mapped item: PASS(first-freeze)",
        lambda r: (_write(r, f"{SCRIPTS_DIR}/s.marquee.json",
                          json.dumps({"item": "s.marquee", "spec": SPEC})),
                   _write(r, "p/e2e_baselines/s.marquee/baseline.json", "{}\n"),
                   _commit(r, "new")), True, "s.marquee PASS(first-freeze)")
    arm("a baseline no script maps is REFUSED BY NAME, even on a first freeze",
        lambda r: (_write(r, "p/e2e_baselines/orphan/baseline.json", "{}\n"), _commit(r, "orphan")),
        False, "orphan FAIL(no input script in test_fixtures/input_scripts names item 'orphan')")
    arm("a deleted baseline with no spec change or declaration: FAIL",
        lambda r: ((r / BASE).unlink(), _commit(r, "drop")), False, "selection.drag FAIL")
    arm("a spec changed and reverted inside the range has NOT changed",
        lambda r: (_write(r, SPEC, "spec: 2\n"), _commit(r, "s"), _write(r, SPEC, "spec: 1\n"),
                   _write(r, BASE, '{"frame_hash": "b"}\n'), _commit(r, "revert + refreeze")),
        False, "selection.drag FAIL")
    arm("two items, one declared: FAIL names only the undeclared one",
        lambda r: (_write(r, BASE, '{"frame_hash": "b"}\n'),
                   _write(r, "p/e2e_baselines/s.lasso/baseline.json", '{"a": 1}\n'),
                   _commit(r, "two\n\nBaseline-Refreeze: selection.drag: white")),
        False, "s.lasso FAIL")

    fails = 0
    ran = 0
    for label, build, want_ok, want_text in arms:
        with tempfile.TemporaryDirectory() as t:
            r = _repo(pathlib.Path(t))
            base = git(r, "rev-parse", "HEAD").strip()
            build(r)
            try:
                ok, lines = check(r, f"{base}..HEAD")
            except Exception as e:  # an arm that crashes is a failed arm, never a pass
                ok, lines = None, [f"CRASH {type(e).__name__}: {e}"]
            ran += 1
            text = "\n".join(lines)
            if ok is not want_ok or want_text not in text:
                fails += 1
                print(f"SELF-TEST FAIL: {label}\n  want ok={want_ok} containing {want_text!r}\n"
                      f"  got  ok={ok}:\n    " + text.replace("\n", "\n    "))
    print(f"check_baseline_spec_change --self-test [{self_id()}]: {ran} arm(s) executed, "
          f"{len(arms)} declared, {fails} failed")
    return 1 if fails or ran != len(arms) or ran == 0 else 0


def main(argv: list[str]) -> int:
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
