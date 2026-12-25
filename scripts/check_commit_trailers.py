#!/usr/bin/env python3
"""The history scrub was a one-time act. Nothing has watched it since.

WHY THIS EXISTS
---------------
On 2026-07-22 this repository's public history was rewritten to strip a
per-commit trailer that embedded a private chat-session URL. That was a
deliberate, expensive, irreversible act: every SHA before it died, and commits
from that era must now be cited by subject line because their hashes no longer
resolve.

The rule that followed it lives in prose, in a project instruction file. Prose
is read by people who read that file, and this repository has spent a fortnight
cataloguing what happens to a rule that no machine enforces. This is that
pattern's sharpest instance yet, because the cost of a lapse is not a red test:
**it is a second history rewrite, or a permanent leak.** A commit message cannot
be edited after it is pushed and fetched without breaking every clone.

Measured at the time this gate was written: `origin/main` carried **zero**
occurrences across 3067 commits — the scrub held. And **five unmerged commits on
a live feature branch each carried one**, queued to merge. The rule had already
lapsed; only the merge had not happened yet. A guard that arrives the week the
first violation appears is a guard that arrived late, which is the argument for
writing it now rather than after the next scrub.

WHAT IT CHECKS
--------------
Every commit message reachable from HEAD (or a supplied range) against a small
set of forbidden patterns. Not file contents — a URL in a source comment is a
different question with a different answer, and conflating them would make this
gate mean two things.

FAILING CLOSED
--------------
A scan that resolves to zero commits REDS rather than reporting success. An
empty scan and a clean scan produce the same green otherwise, and this
repository has shipped that exact fault twice in one fortnight: a corpus
generator that wrote nothing and reported success, and a resolver that answered
`{}` for a kind it did not recognise. The rule adopted from that, and applied
here in this order: **a gate must be shown to fail on an empty input set before
it is allowed to pass on a full one** (`--self-test` proves both).

WHAT THIS DELIBERATELY DOES NOT DO
----------------------------------
* It does not scan working-tree files. A chat URL pasted into a doc is a
  content question; this is a HISTORY question, and history is the one that
  cannot be fixed with an ordinary commit.
* It cannot see a commit that has not been written yet, which is the whole
  reason it belongs in CI on every push rather than in a local hook only.
* It says nothing about `Co-Authored-By`, which is CORRECT and stays. The scrub
  removed session URLs; it deliberately kept authorship attribution, and a gate
  that swept both would quietly undo a decision it was never asked about.
"""

from __future__ import annotations

import argparse
import ast
import contextlib
import hashlib
import io
import os
import re
import pathlib
import subprocess
import sys
import tempfile

# The forbidden shapes. Assembled from parts so that this file's own source can
# be grepped for the literal without matching, and so a commit message
# DESCRIBING the rule (like the one that adds this gate) does not trip it.
_SESSION_KEY = "Claude" + "-Session"
_HOST = r"claude\.ai"

# Also the key in the middle of a line, when a session's id or address follows it, and the address of a session or a chat without its
# scheme: both name the session as a trailer does. A sentence that names the key with its colon passes.
FORBIDDEN = [
    (re.compile(rf"^\s*{re.escape(_SESSION_KEY)}\s*:"
                rf"|{re.escape(_SESSION_KEY)}\s*:\s*(?:https?://|{_HOST}/|[\w-]*session_\w|[0-9a-f][0-9a-f-]{{7}})", re.I | re.M),
     f"a {_SESSION_KEY} trailer"),
    (re.compile(rf"https?://(?:[\w.-]+\.)?{_HOST}/\S+"
                rf"|(?<![\w.-])(?:[\w-]+\.)*{_HOST}/(?:code/session_|chat/)\w+", re.I),
     "a chat-service session URL"),
]

# Attribution the scrub deliberately KEPT. Named here so a future reader does
# not "tidy" it into the forbidden list.
PRESERVED = "Co-Authored-By"

# What a finding prints in place of the matched text. A CI log on a public
# repository is public (desk PX).
WITHHELD = "matched text withheld: this log is public"

ROOT = pathlib.Path(__file__).resolve().parent.parent


def self_id() -> str:
    """This file's own content hash, printed in every verdict (desk ML).

    Its two siblings, `check_private_paths.py` and `check_pr_descriptions.py`,
    already name the bytes that printed each verdict; this gate printed a bare
    `FAIL:`, so a CI log could not say WHICH copy of it ran. It is the same
    form as salt's copy -- sha256 of the file, first 16 hex -- so one reader
    can compare the ids across repos. Arm 7 recomputes it rather than trusting
    it.
    """
    try:
        return hashlib.sha256(
            pathlib.Path(__file__).read_bytes()).hexdigest()[:16]
    except OSError:
        return "unreadable"


def _git_env() -> dict[str, str]:
    """Subprocess env with replace refs disabled (matches .githooks/pre-push)."""
    return {**os.environ, "GIT_NO_REPLACE_OBJECTS": "1"}


def _commits_with_encoding(rev_range: str) -> list[tuple[str, str, str]]:
    """(sha, encoding, message) for every commit in `rev_range`, newest first."""
    out = subprocess.run(
        ["git", "log", "--no-show-signature", "--encoding=UTF-8", "--format=%H%x00%e%x00%B%x00", rev_range],
        cwd=ROOT, env=_git_env(), capture_output=True, text=True, encoding="utf-8", errors="replace", check=True,
    ).stdout
    toks = out.split("\0")
    return [(sha.strip(), enc.strip(), body.strip("\n")) for sha, enc, body in zip(toks[0::3], toks[1::3], toks[2::3]) if sha.strip()]


def commit_messages(rev_range: str) -> list[tuple[str, str]]:
    """(sha, message) for every commit in `rev_range`, newest first."""
    return [(sha, body) for sha, _, body in _commits_with_encoding(rev_range)]


def non_utf8_encodings(rev_range: str) -> list[tuple[str, str]]:
    """(sha, encoding) for commits declaring a non-UTF-8 encoding header."""
    return [(sha, enc) for sha, enc, _ in _commits_with_encoding(rev_range) if enc and enc.lower() not in ("utf-8", "utf8")]


def tracked_files() -> list[tuple[str, str]]:
    """Every tracked TEXT file, as (path, contents).

    WHY THIS EXISTS. The trailer gate scanned commit MESSAGES only, and said so
    proudly — it is a history gate. But on 2026-08-05 the windows seat found a
    real session URL sitting in his hook's proof script AS TEST DATA, caught it
    by eye, and sanitised it before sending. **Nothing in this repository would
    have caught it.** A forbidden string in a FILE ships to a public repo just
    as surely as one in a commit message, and the message gate is structurally
    blind to it — it is not scanning the wrong thing, it is scanning a
    different thing.

    Same FORBIDDEN list, deliberately: the patterns have exactly one definition
    in this tree and both scans read it.

    This file needs no exemption. Its patterns are assembled from parts
    (`_SESSION_KEY`, `_HOST`) precisely so its own source never matches them —
    verified by the self-test, which would otherwise pass vacuously by
    excluding the only interesting file.
    """
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT,
                         capture_output=True, text=True, encoding="utf-8",
                         check=True)
    rows: list[tuple[str, str]] = []
    missing: list[str] = []
    for rel in out.stdout.split("\0"):
        if not rel:
            continue
        path = ROOT / rel
        try:
            # Both words (2026-12-25): a file with one byte that is not UTF-8 was skipped WHOLE, and so was every file
            # in UTF-16; a forbidden line in either passed unread. `errors="replace"` reads the first, and with the
            # NULs taken out the ASCII of the second stands in one piece.
            text = path.read_text(encoding="utf-8", errors="replace").replace("\0", "")
        except IsADirectoryError:
            continue  # a submodule directory
        except FileNotFoundError:
            if path.is_symlink():
                continue  # a symlink pointing nowhere is tracked but unreadable
            missing.append(rel)  # a tracked file absent under ROOT: list and tree disagree
            continue
        rows.append((rel, text))
    if missing:
        print(f"FAIL [gate {self_id()}]: {len(missing)} tracked file(s) listed by git but absent under "
              f"{ROOT}: {missing[:3]}{' ...' if len(missing) > 3 else ''}. The file list "
              "and the tree being scanned are not the same repository.")
        raise SystemExit(1)
    return rows


def scan(rows: list[tuple[str, str]]) -> list[tuple[str, str, int]]:
    """(where, what, lineno) for every violation found: the 1-based line on
    which the match begins.

    NEVER the matched text (desk PX). A CI log on a public repository is
    public, and a caller that never receives the text cannot republish it.
    Three fields, because the callers unpack three."""
    bad = []
    for sha, body in rows:
        for pattern, what in FORBIDDEN:
            m = pattern.search(body)
            if m:
                # The trailer pattern's `^\s*` can take the line break before
                # the key with it; the line is the one the key is on.
                start = m.start() + len(m.group(0)) - len(m.group(0).lstrip())
                bad.append((sha, what, body.count("\n", 0, start) + 1))
    return bad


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
    """Prove the gate FAILS on an empty scan and on a planted violation, in
    that order, before trusting any green it reports."""
    global ROOT  # arm 6 rebinds it over a scratch repo and restores it
    failures = []

    # 1. THE EMPTY SET, FIRST. A scan with nothing in it must not read as clean.
    if scan([]) != []:
        failures.append("scan([]) should find nothing to report")
    #    ...and the caller must refuse it. That is the fail-closed contract.
    if not _is_empty_scan_fatal([]):
        failures.append("an empty commit set must be FATAL, not green")

    # 2. A planted violation of each shape must be caught.
    # One shape each, so the count is unambiguous. (The first draft planted a
    # message carrying BOTH and asserted 2; it found 3, because a trailer whose
    # value is a URL is legitimately two findings. The self-test caught the
    # ASSERTION, not the gate -- kept as written because a reader will
    # otherwise make the same arithmetic slip.)
    planted_trailer = [("aaa1", f"Subject\n\n{_SESSION_KEY}: session_x\n")]
    # ASSEMBLED, not written literally — the same trick FORBIDDEN itself uses,
    # and for a sharper reason since 2026-08-05: this gate now scans FILE
    # CONTENTS, and its first run caught THIS LINE, which used to carry the URL
    # verbatim. A detector's test data contains the thing it detects, so a
    # detector that also scans files must never spell its own fixture out.
    planted_url = [("aaa2", "Subject\n\nSee https://" + _HOST.replace(chr(92), "")
                    + "/code/session_abc\n")]
    if len(scan(planted_trailer)) != 1:
        failures.append(f"trailer shape must be caught, got {len(scan(planted_trailer))}")
    if len(scan(planted_url)) != 1:
        failures.append(f"URL shape must be caught, got {len(scan(planted_url))}")
    if len(scan(planted_trailer + planted_url)) != 2:
        failures.append("both shapes together must yield two findings")

    # 3. A clean message, INCLUDING the attribution the scrub kept, must pass.
    clean = [("bbb1", f"Subject\n\nBody.\n\n{PRESERVED}: Claude <noreply@anthropic.com>\n")]
    if scan(clean):
        failures.append(f"{PRESERVED} must not be treated as forbidden")

    # 4. The gate must not fire on a message that merely NAMES the rule, or the
    #    commit adding this gate could not describe what it does.
    meta = [("ccc1", "Subject\n\nThis gate forbids session-URL trailers.\n")]
    if scan(meta):
        failures.append("a message describing the rule must not trip it")

    # 5. THE SCAN MUST NOT DEPEND ON THE CALLER'S CWD. Hand-run from another
    #    repository, `git ls-files` and `git log` used to answer about THAT
    #    repo. Measured here on 2026-09-14 before the repair, in a throwaway
    #    repo holding one file and one commit: `tracked_files()` returned
    #    **0 rows** (the foreign name does not exist under ROOT, so the read
    #    raised FileNotFoundError and was swallowed as "binary"), and
    #    `commit_messages("HEAD")` returned the FOREIGN commit -- 1 row where
    #    ROOT has 3615. A vacuous scan and a scan of the wrong repository, both
    #    silent. The empty-scan rule catches the first only when the caller
    #    happens to route it through `_is_empty_scan_fatal`; nothing at all
    #    caught the second. Ported from salt's copy, which fixed all three call
    #    sites and armed one of them; both readers are armed here because both
    #    were measured to move.
    #    ⛔ THE FOREIGN REPO HOLDS A NAME ROOT ALSO HAS, AND THAT CHOICE IS THE
    #    ARM. A foreign file ROOT lacks is caught one frame earlier by arm 6's
    #    refusal, so the cwd assertion below would never be reached and would be
    #    a guard no mutant can kill (`two-guards-one-predicate`). Sharing the
    #    name puts the refusal out of the way and leaves the count -- 1 file
    #    from the foreign list against ROOT's whole tree -- as the only thing
    #    that can fire. Driven: with `cwd=ROOT` removed from `git ls-files`,
    #    this is the assertion that reds.
    here = os.getcwd()
    shared = "README.md"
    if not (ROOT / shared).is_file():
        failures.append(f"the cwd arm's fixture needs a file ROOT has; {shared} is not one")
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(["git", "init", "-q"], cwd=tmp, check=True)
        pathlib.Path(tmp, shared).write_text("a foreign README\n", encoding="utf-8", newline="\n")
        subprocess.run(["git", "add", shared], cwd=tmp, check=True)
        subprocess.run(["git", "-c", "user.email=self@test", "-c", "user.name=self",
                        "commit", "-q", "-m", "a foreign commit"], cwd=tmp, check=True)
        try:
            os.chdir(tmp)
            from_foreign = tracked_files()
            msgs_foreign = commit_messages("HEAD")
        finally:
            os.chdir(here)
    from_root = tracked_files()
    msgs_root = commit_messages("HEAD")
    if len(from_root) < 2:
        failures.append("the cwd arm is vacuous: ROOT itself lists fewer than two "
                        f"tracked files ({len(from_root)})")
    if len(from_foreign) != len(from_root):
        failures.append("tracked_files() must not depend on cwd: "
                        f"{len(from_foreign)} from a foreign repo vs {len(from_root)} from ROOT")
    if len(msgs_root) < 2:
        failures.append("the cwd arm is vacuous: ROOT itself has fewer than two commits "
                        f"({len(msgs_root)})")
    if len(msgs_foreign) != len(msgs_root):
        failures.append("commit_messages() must not depend on cwd: "
                        f"{len(msgs_foreign)} from a foreign repo vs {len(msgs_root)} from ROOT")

    #    ...and the third git call is armed too, because a repair with no arm
    #    is what this port exists to correct. `--is-shallow-repository` answers
    #    `true` exactly when `.git/shallow` exists, so a scratch repo with that
    #    file planted is a foreign SHALLOW repo: run from inside it, is_shallow()
    #    must still answer about ROOT, which is not shallow.
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(["git", "init", "-q"], cwd=tmp, check=True)
        pathlib.Path(tmp, ".git", "shallow").write_text("", encoding="utf-8", newline="\n")
        try:
            os.chdir(tmp)
            shallow_says = is_shallow()
        finally:
            os.chdir(here)
    if shallow_says:
        failures.append("is_shallow() must not depend on cwd: it reported the FOREIGN "
                        "repo's shallowness while ROOT is not shallow")

    # 6. A TRACKED FILE THE TREE DOES NOT HAVE MUST REFUSE, NOT BE SKIPPED.
    #    This is the arm salt's copy does not carry, and it is the half that
    #    makes arm 5's defect SILENT: every "absent under ROOT" name used to
    #    leave by the same door as a binary. Driven against a scratch repo by
    #    rebinding ROOT, because the only honest subject is a real disagreement
    #    between `git ls-files` and the tree.
    saved_root = ROOT
    try:
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run(["git", "init", "-q"], cwd=tmp, check=True)
            victim = pathlib.Path(tmp, "TRACKED-THEN-DELETED.txt")
            victim.write_text("present at add time\n", encoding="utf-8", newline="\n")
            subprocess.run(["git", "add", victim.name], cwd=tmp, check=True)
            ROOT = pathlib.Path(tmp)
            # ⛔ THE CONTROL CATCHES SystemExit, AND THAT IS NOT DEFENSIVENESS.
            # An uncaught refusal here leaves the function before the
            # `SELF-TEST FAIL` lines are printed, so EVERY earlier arm's
            # finding is swallowed and only this arm's refusal text survives.
            # Measured: with `cwd=ROOT` dropped from `git ls-files`, arm 5
            # recorded its failure correctly and the run printed nothing but
            # arm 6's refusal -- a correct red carrying the wrong diagnosis.
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    present = tracked_files()
                if len(present) != 1:
                    failures.append("the missing-file arm's own control failed: a present "
                                    f"tracked file must be read, got {len(present)} rows")
            except SystemExit:
                failures.append("the missing-file arm's own control failed: a present "
                                "tracked file must be read, not refused")
            victim.unlink()
            # The refusal PRINTS, and its print belongs to the arm, not to the
            # self-test's own report: a bare `FAIL:` line inside a run that
            # ends `OK` is exactly the reading a hurried eye gets wrong.
            said = io.StringIO()
            try:
                with contextlib.redirect_stdout(said):
                    tracked_files()
                failures.append("a tracked file absent under ROOT must REFUSE, not be "
                                "skipped as if it were binary")
            except SystemExit as e:
                if e.code != 1:
                    failures.append(f"the missing-file refusal must exit 1, got {e.code}")
                if victim.name not in said.getvalue():
                    failures.append("the missing-file refusal must NAME the absent file; "
                                    f"it said {said.getvalue()!r}")
    finally:
        ROOT = saved_root
    #    ...and the restore is ASSERTED, not merely written. Arm 6 is the last
    #    arm, so a `finally` that stopped running would leave ROOT pointing at
    #    a deleted temporary directory with every arm still green -- and this
    #    module is IMPORTED by the pre-push hook, which then scans nothing.
    if ROOT != saved_root:
        failures.append("arm 6 left ROOT at "
                        f"{ROOT.as_posix()}, not {saved_root.as_posix()}")

    # 7. EVERY VERDICT NAMES THE BYTES THAT PRINTED IT (desk ML). This gate's
    #    two siblings print `[gate <16-hex>]` on every verdict and this one
    #    printed a bare `FAIL:`, so a CI log could not say WHICH copy ran --
    #    and it runs from two workflows and is imported by a hook. Two passes,
    #    deliberately: the CENSUS finds every verdict string in this file's
    #    AST, so a verdict added later is counted without anyone listing it;
    #    the DRIVE runs main() into each one against a scratch repo and reads
    #    what it PRINTED, because a hit on the source is a label, not the
    #    instrument. See `_verdict_arm`.
    arm7, sites = _verdict_arm()
    failures.extend(arm7)
    failures.extend(_encoding_arm())

    for f in failures:
        print(f"SELF-TEST FAIL: {f}")
    print(_self_test_verdict(failures, sites))
    return 1 if failures else 0


def _self_test_verdict(failures: list[str], sites: int) -> str:
    """The self-test's summary line, as a function so arm 7 can drive it."""
    if failures:
        return (f"check_commit_trailers SELF-TEST [gate {self_id()}]: FAIL "
                f"({len(failures)} finding(s) above)")
    return (f"check_commit_trailers SELF-TEST [gate {self_id()}]: OK "
            "(empty scan fatal proven FIRST, both forbidden shapes caught, "
            f"{PRESERVED} preserved, self-describing message safe, cwd-independent, "
            f"absent tracked file refused, all {sites} verdict sites driven and naming the gate, "
            "findings give their site and line and never their text)")


# A verdict string opens with one of these. Kept in one place because the
# census and this comment would otherwise disagree the first time a verdict
# is reworded.
_VERDICT_LEAD = re.compile(r"(FAIL|check_commit_trailers)\b")


def _verdict_sites() -> dict[tuple[int, int], re.Pattern]:
    """{(line, col): pattern} for every verdict string in this file.

    A verdict string is a str literal or f-string whose LEADING literal opens
    with `_VERDICT_LEAD`. Each becomes a pattern for the text it prints:
    literal parts escaped, each interpolation `[^\\n]*?`. The literal parts
    inside an f-string are nodes of their own, so they are skipped as
    stand-alone strings -- otherwise every f-string verdict would be counted
    twice, once whole and once as its opening fragment.
    """
    tree = ast.parse(pathlib.Path(__file__).read_text(encoding="utf-8"))
    inner = {id(v) for node in ast.walk(tree) if isinstance(node, ast.JoinedStr)
             for v in node.values}
    sites = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.JoinedStr):
            parts = node.values
        elif (isinstance(node, ast.Constant) and isinstance(node.value, str)
              and id(node) not in inner):
            parts = [node]
        else:
            continue
        lead = parts[0] if parts else None
        if not (isinstance(lead, ast.Constant) and _VERDICT_LEAD.match(lead.value)):
            continue
        sites[(node.lineno, node.col_offset)] = re.compile("".join(
            re.escape(p.value) if isinstance(p, ast.Constant) else r"[^\n]*?"
            for p in parts))
    return sites


def _drive(root: pathlib.Path, argv: list[str]) -> tuple[object, str]:
    """main(argv) run against `root`: (exit code, everything it printed).

    A refusal that raises SystemExit is caught and reported as its code, since
    the missing-file verdict leaves that way."""
    global ROOT
    saved, ROOT = ROOT, root
    said = io.StringIO()
    try:
        with contextlib.redirect_stdout(said):
            try:
                rc = main(argv)
            except SystemExit as e:
                rc = e.code
    finally:
        ROOT = saved
    return rc, said.getvalue()


def _scratch_repo(where: pathlib.Path, files: dict[str, bytes], message: str) -> None:
    """A one-commit repository at `where`. `--no-verify`, because a planted
    trailer is the point and a caller's global hook would refuse it."""
    where.mkdir()
    subprocess.run(["git", "init", "-q"], cwd=where, check=True)
    for name, data in files.items():
        (where / name).parent.mkdir(parents=True, exist_ok=True)
        (where / name).write_bytes(data)
    if files:
        subprocess.run(["git", "add", "--", *files], cwd=where, check=True)
    subprocess.run(["git", "-c", "user.email=self@test", "-c", "user.name=self",
                    "-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "--allow-empty",
                    "-m", message], cwd=where, check=True)


def _verdict_arm() -> tuple[list[str], int]:
    """Arm 7: (findings, how many verdict sites the census found).

    Every driven output must match EXACTLY ONE census site, name the gate on
    its first line, and say OK or FAIL as the outcome was a pass or a failure;
    every site must be reached; and a table row must exit with its code.
    (The word check was added after a mutant that made the failing summary
    say OK survived: matching a site says WHICH verdict printed, not whether
    it told the truth.)
    ⛔ THE EXPECTED ID IS COMPUTED HERE, NEVER READ FROM self_id(): a
    self_id() returning any constant 16-hex would otherwise agree with itself
    on every line and the arm could not fail.
    """
    global ROOT
    want = hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest()[:16]
    sites = _verdict_sites()
    findings: list[str] = []
    reached: set[tuple[int, int]] = set()

    def check(name: str, said: str, passed: bool) -> None:
        first = said.splitlines()[0] if said else ""
        hits = [s for s, pat in sites.items() if pat.match(said)]
        if len(hits) != 1:
            findings.append(f"arm 7, {name}: the output matched {len(hits)} verdict "
                            f"site(s), want exactly 1: {first!r}")
        reached.update(hits)
        if f"[gate {want}]" not in first:
            findings.append(f"arm 7, {name}: the verdict does not name the gate "
                            f"{want}: {first!r}")
        says = (re.search(r"\]: OK\b", first) is not None,
                re.search(r"\bFAIL\b", first) is not None)
        if says != (passed, not passed):
            findings.append(f"arm 7, {name}: the verdict word disagrees with a "
                            f"{'pass' if passed else 'failure'}: {first!r}")

    # Planted shapes ASSEMBLED, as arm 2 does: this file scans file contents.
    # `secret` is the planted TEXT of each finding. It must never reach the
    # output: a CI log on this repository is public (desk PX), and the line
    # above a finding already names its site.
    secret = "zz_withheld_" + "payload"
    url = "https://" + _HOST.replace(chr(92), "") + "/code/" + secret
    text = {"a.txt": b"clean text\n"}
    table = [  # (name, files, message, argv, exit code, what to do after the commit)
        ("a shallow clone", text, "clean", [], 1, "shallow"),
        ("an unreadable range", text, "clean", ["--range", "no-such-ref"], 1, None),
        ("an empty range", text, "clean", ["--range", "HEAD..HEAD"], 1, None),
        # The trailer carries a URL, as the harness writes it. The trailer
        # pattern's own echo is only its key (its `^\s*` swallows the line
        # break), so it is the URL finding beside it that would print the text.
        ("a trailer in a message", text, f"subject\n\n{_SESSION_KEY}: {url}\n", [], 1, None),
        # A repository that tracks NOTHING: since 2026-12-25 every tracked file is read, so no file's bytes make
        # the list empty any more.
        ("no tracked file", {}, "clean", [], 1, None),
        # The two rows the words of tracked_files() are for. Each has a clean text file beside it, so that without
        # the words the verdict is OK (exit 0) and not the empty scan's FAIL.
        ("a URL in a file with a byte that is not UTF-8", {**text, "bad-byte.txt": b"caf\xe9\n" + url.encode("ascii") + b"\n"},
         "clean", [], 1, None),
        ("a URL in a file in UTF-16", {**text, "wide.txt": b"\xff\xfe" + ("first\n" + url + "\n").encode("utf-16-le")},
         "clean", [], 1, None),
        # Nested and longer than twelve characters, so a print that shortened
        # the path (to the sha's width, or to its basename) is caught by arm 8.
        ("a URL in a file", {"sub/planted-path-longer-than-twelve.txt": url.encode("ascii")}, "clean", [], 1, None),
        ("a tracked file missing", text, "clean", [], 1, "unlink"),
        ("a clean repository", text, "clean", [], 0, None),
    ]
    saved_root = ROOT
    with tempfile.TemporaryDirectory() as tmp:
        for i, (name, files, message, argv, code, after) in enumerate(table):
            repo = pathlib.Path(tmp, str(i))
            _scratch_repo(repo, files, message)
            if after == "shallow":
                (repo / ".git" / "shallow").write_text("", encoding="utf-8", newline="\n")
            elif after == "unlink":
                (repo / "a.txt").unlink()
            rc, said = _drive(repo, argv)
            if rc != code:
                findings.append(f"arm 7, {name}: exit {rc}, want {code}")
            check(name, said, code == 0)
            # 8. A FINDING GIVES ITS SITE AND LINE AND NEVER ITS TEXT (desk PX).
            #    The site is the sha or the path, and the text is what matched.
            if secret in said:
                findings.append(f"arm 8, {name}: the matched text reached the output")
            head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=repo, capture_output=True,
                                  text=True, encoding="utf-8", check=True).stdout.strip()
            where = {"a trailer in a message": (head[:12], 3), "a URL in a file": ("sub/planted-path-longer-than-twelve.txt", 1),
                     "a URL in a file with a byte that is not UTF-8": ("bad-byte.txt", 2),
                     "a URL in a file in UTF-16": ("wide.txt", 2)}
            if name in where:
                site, lineno = where[name]
                if f"  {site}  " not in said:
                    findings.append(f"arm 8, {name}: the finding does not name its site {site}")
                if f"(line {lineno}; {WITHHELD})" not in said:
                    findings.append(f"arm 8, {name}: the finding does not give line {lineno}")
    # ...and the scan itself: its third field is a line number, and no field
    # carries the text (a caller that never receives it cannot print it).
    rows = scan([("w", f"subject\n\n{_SESSION_KEY}: {url}\n")])
    if len(rows) != 2 or any(r[2] != 3 for r in rows):
        findings.append(f"arm 8: scan must return line 3 for both findings, got "
                     f"{[r[2] if isinstance(r[2], int) else type(r[2]).__name__ for r in rows]}")
    if any(secret in str(field) for r in rows for field in r):
        findings.append("arm 8: scan returned the matched text")
    # The self-test's own summary cannot be driven by running the self-test
    # inside itself, so its formatter is driven directly, both ways. What that
    # leaves unwitnessed, and is recorded rather than faked: self_test() not
    # PRINTING the line at all. Its exit code still carries the verdict.
    check("the self-test passing", _self_test_verdict([], len(sites)), True)
    check("the self-test failing", _self_test_verdict(["x"], len(sites)), False)

    for line, col in sorted(set(sites) - reached):
        findings.append(f"arm 7: the verdict string at line {line} was never driven; "
                        "give it a row in the table")
    if ROOT != saved_root:
        findings.append(f"arm 7 left ROOT at {ROOT.as_posix()}")
    return findings, len(sites)


def _encoding_arm() -> list[str]:
    """Arm 8. Non-UTF-8 commit encoding header (IBM037) and hostile logOutputEncoding=UTF-16."""
    global ROOT
    saved, fails = ROOT, []
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            ROOT = pathlib.Path(td)
            g = lambda *a: subprocess.run(["git", "-C", td, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false",
                                           "-c", "gc.auto=0", "-c", "maintenance.auto=false", *a],
                                          check=True, capture_output=True, text=True, encoding="utf-8").stdout.strip()
            g("init", "-q", "-b", "main")
            (ROOT / "a").write_bytes(b"1\n")
            g("add", "a"); g("commit", "-qm", "base"); b = g("rev-parse", "HEAD")
            (ROOT / "a").write_bytes(b"2\n")
            g("add", "a"); g("-c", "i18n.commitEncoding=IBM037", "commit", "-qm", "encoded")
            g("config", "i18n.logOutputEncoding", "UTF-16")
            import contextlib, io
            if len(non_utf8_encodings(f"{b}..HEAD")) != 1:
                fails.append("non_utf8_encodings must report IBM037 commit encoding even under logOutputEncoding=UTF-16")
            for rev in (f"{b}..HEAD", "HEAD"):
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    rc = main(["--range", rev])
                if rc != 1:
                    fails.append(f"--range {rev} must refuse IBM037 commit encoding (got {rc})")
                if "IBM037" in buf.getvalue():
                    fails.append(f"--range {rev} must withhold the encoding header name (free text)")
            if non_utf8_encodings(b):
                fails.append("UTF-8 commit must not be flagged by non_utf8_encodings")
    finally:
        ROOT = saved
    return fails


def _is_empty_scan_fatal(rows) -> bool:
    """The fail-closed rule, as a function so the self-test can prove it."""
    return len(rows) == 0


def is_shallow() -> bool:
    """A shallow clone would let this gate scan ONE commit and call it clean.

    `actions/checkout@v4` defaults to `fetch-depth: 1`. A history gate run
    against a one-commit clone is the decorative instrument this repository
    keeps finding: green, cheap, and measuring almost nothing. The CI step
    therefore sets `fetch-depth: 0`, and this refuses to run without it rather
    than trusting the workflow to stay correct.
    """
    out = subprocess.run(["git", "rev-parse", "--is-shallow-repository"], cwd=ROOT,
                         capture_output=True, text=True, encoding="utf-8")
    return out.stdout.strip() == "true"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--range", default="HEAD",
                    help="git revision range to scan (default: all of HEAD)")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)

    if args.self_test:
        return self_test()

    if is_shallow():
        print(f"FAIL [gate {self_id()}]: this is a SHALLOW clone, so history is not all here and a "
              "clean result would be meaningless.\n"
              "      A history gate on a one-commit checkout scans one commit "
              "and reports success.\n"
              "      CI must check out with `fetch-depth: 0` for this job.")
        return 1

    try:
        raw = _commits_with_encoding(args.range)
        rows = [(sha, body) for sha, _, body in raw]
        bad_enc = [(sha, enc) for sha, enc, _ in raw if enc and enc.lower() not in ("utf-8", "utf8")]
    except subprocess.CalledProcessError as e:
        # NAME THE REPOSITORY, because the commonest cause of this is a range
        # that belongs to a DIFFERENT one. Since this gate reads ROOT rather
        # than the caller's cwd, running it from inside another checkout and
        # handing it that checkout's shas lands exactly here -- and without the
        # path the message reads as "git is broken" rather than "you pointed me
        # at the wrong tree." Measured: it cost one CI red to diagnose.
        print(f"FAIL [gate {self_id()}]: could not read history for '{args.range}' in "
              f"{ROOT.as_posix()} -- that is the repository this gate reads, "
              f"whatever directory it was run from. If the range belongs to a "
              f"different checkout, run THAT checkout's copy of this gate.\n"
              f"      {e}")
        return 1

    # FAIL CLOSED: nothing scanned is not the same as nothing wrong.
    if _is_empty_scan_fatal(rows):
        print(f"FAIL [gate {self_id()}]: scanned ZERO commits for '{args.range}'. An empty scan is "
              f"not a clean scan — this gate refuses to report success on it.")
        return 1

    bad = scan(rows) + [(sha, "an encoding header that is not UTF-8", 0) for sha, _ in bad_enc]
    if bad:
        print(f"FAIL [gate {self_id()}]: {len(bad)} commit message(s) carry a forbidden trailer.\n")
        print("This repository's public history was rewritten on 2026-07-22 to")
        print("remove exactly this. A commit that reaches a published branch")
        print("cannot be edited without breaking every clone, so this must be")
        print("fixed BEFORE the merge, by rewriting the offending messages.\n")
        # The site and the line, never the text (desk PX).
        for sha, what, lineno in bad:
            print(f"  {sha[:12]}  {what}  (line {lineno}; {WITHHELD})")
        print("\nTo repair an unpushed range:  git rebase -i <base>, mark each commit named above `reword`, "
              "and delete the line from its message.")
        print("For a pushed feature branch, rewrite and force-push THAT branch "
              "before merging — never after.")
        return 1

    # SECOND SUBJECT, added 2026-08-05: the FILE CONTENTS. A forbidden string
    # in a tracked file ships to a public repo exactly as surely as one in a
    # commit message, and the message scan above is structurally blind to it.
    # The windows seat found a real session URL in his hook's proof script, as
    # test data, and caught it BY EYE.
    files = tracked_files()
    if not files:
        print(f"FAIL [gate {self_id()}]: scanned ZERO tracked files. An empty scan is a failure, "
              "not a pass — the ls-files call or the decode filter has drifted.")
        return 1
    bad_files = scan(files)
    if bad_files:
        print(f"FAIL [gate {self_id()}]: {len(bad_files)} tracked file(s) carry a forbidden string.\n")
        print("Unlike a commit message this is trivially fixable — edit the file")
        print("— but only BEFORE it is pushed. This repository is public.\n")
        for path, what, lineno in bad_files:
            print(f"  {path}  {what}  (line {lineno}; {WITHHELD})")
        return 1

    print(f"check_commit_trailers [gate {self_id()}]: OK ({len(rows)} commit messages and "
          f"{len(files)} tracked files scanned, 0 forbidden strings; "
          f"{PRESERVED} attribution untouched)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
