#!/usr/bin/env python3
"""Enforce explicit text encoding and newline handling in shared Python.

THE RULE: every text-mode file open in shared Python states its encoding, and
every text-mode WRITE states its newline handling.

    open(p)                          -> open(p, encoding="utf-8")
    open(p, "w")                     -> open(p, "w", encoding="utf-8", newline="")
    Path(p).read_text()              -> Path(p).read_text(encoding="utf-8")
    Path(p).write_text(s)            -> Path(p).write_text(s, encoding="utf-8", newline="")

WHY THIS CHECK EXISTS: on 2026-07-28 this project's CI gates ran on Windows for
the first time -- every gate to date had only ever run on macOS and Linux, both
of which default to UTF-8 and LF. 11 of 24 gate invocations failed, and not one
of the failures was a real defect in repo content. Two platform defects, each
invisible by construction on the platforms that had been trusted:

  * ENCODING. Python without an explicit `encoding=` uses the LOCALE codec, which
    is cp1252 on this Windows box. `workspace_interpreter/loader.py:82` was a
    bare `with open(fpath, "r")`, and it died with UnicodeDecodeError on
    `workspace/panels/concepts.yaml` at the first em-dash. That is the MILD
    outcome. The severe one is silent: cp1252 decodes most of UTF-8's high
    bytes to *something*, so a spec file full of em-dash, section-sign and
    ellipsis -- which `workspace/*.yaml` is -- can be read as plausible garbage
    instead of raising. `workspace/*.yaml` is the executable meaning of this
    whole project. A silently mis-decoded spec is worse than a crash.

  * NEWLINE. Text-mode writes translate "\\n" to "\\r\\n" on Windows, so every
    generated corpus byte-differed from its committed golden and seven
    freshness gates went red on data that was perfectly current. Proven at the
    time: the regenerated `workspace.json`, all 40,376 lines, was byte-identical
    to the committed golden once CR was stripped.

    The newline half is GATE NOISE, not data corruption: `.gitattributes` line 5
    is `* text=auto eol=lf` under the comment "LF is law in this repository", so
    git normalises on commit and a Windows working tree cannot corrupt a shared
    golden. It is fixed so the gates pass honestly, not to protect the data.

CENSUS AT THE TIME OF THE FIX (shared Python, frozen ports excluded):
91 sites missing `encoding=`, 37 missing `newline=`. That count is itself a
lesson. Two seats independently grepped for it and got 69 and 73; the truth was
neither. Grep cannot span a call split across lines, and it cannot tell
`open(p, "rb")` -- which correctly carries no encoding -- from `open(p, "r")`.
The 73 was 69 real sites plus 4 binary-mode opens counted as defects. And BOTH
numbers missed 22 `Path.read_text`/`write_text` sites entirely, because both
seats had grepped for `open(`. This gate walks the AST for exactly that reason,
and covers pathlib from its first commit so that CI does not institutionalise
the blind spot the two humanish instruments shared.

SCOPE: git-tracked `*.py`, excluding the two ports FROZEN at tag
`five-port-parity` (`jas/`, `jas_ocaml/`) per POLICY.md. Tracking is the honest
definition of "what this project authors" -- it excludes `.venv/`, build trees
and vendored code by construction rather than by a skip list that rots. The
frozen ports carry 43 encoding and 7 newline sites of their own; they are
deliberately NOT swept, because honoring the tag outranks platform hygiene in
code that is not built here.

WHAT THIS CHECK DELIBERATELY CANNOT SEE -- stated because a gate whose blind
spots are unknown is the defect it exists to prevent, one level up. Each was
measured over the scope on 2026-07-28, not guessed:

  * SUBPROCESS TEXT PIPES -- NO LONGER A BLIND SPOT. This section used to say
    "17 sites ... the largest thing the gate misses ... out of scope because
    the fix is not uniform: some of those pipes carry bytes that are genuinely
    not UTF-8." The prediction came true on 2026-08-02, on the Windows lane,
    eleven days later. THE STATED REASON WAS ALSO FALSE: measured, every
    exposed pipe in this tree carries either a roundtrip CLI's JSON (UTF-8 by
    definition) or `git ls-files` paths (git quotes non-ASCII by default, and
    this repository has ZERO non-ASCII tracked paths). Not one carried bytes
    that are genuinely not UTF-8. The scan is now AST-based and covers them;
    cases (j)-(m) below pin the four shapes.

    The count was wrong too, and instructively: a line-oriented census of this
    same class missed THREE sites that the AST walk finds, because the calls
    span lines. Case (i) below had already written down why -- "precisely what
    a line-oriented grep cannot see, and why this walks the AST" -- and the
    census was run with a grep anyway.
  * ATTRIBUTE `.open()` CALLS. `os.open` (flags, no encoding), and
    `gzip`/`bz2`/`lzma`/`zipfile`/`tarfile`/`shelve`/`dbm`.open all take an
    `open` name with different semantics; flagging them would be an overcount.
    Measured: 0 in scope today. `io.open`, `codecs.open` and `Path(...).open()`
    DO take `encoding=` and would be genuine findings -- also measured 0 today,
    so the gate would not see one if it were introduced tomorrow.
  * CSV WRITERS. `csv.writer` needs `newline=""` on its underlying handle on
    every platform, not just Windows. Measured: 0 in scope.
  * `os.fdopen` OVER A `mkstemp` HANDLE: 0 sites. The named temporary files
    were listed here too, "1 site", until 2026-12-18, when the first fixture
    with an accent reached that site on the Windows lane. They are scanned now.
  * WRAPPED OPENS. A helper that opens a file on its caller's behalf is judged
    at the helper, which is correct, but a helper in an unscanned tree is
    invisible.
  * DYNAMIC MODES. `open(p, mode)` where `mode` is a variable is treated as
    text (the conservative reading: it demands an encoding). A binary open
    written that way would be a false positive; measured 0 today.

EXEMPTION: a line carrying the marker `encoding-exempt` in a comment is
skipped, and the marker must be on the line where the call STARTS. Use it only
where an explicit encoding would be wrong, and say why on the same line.
"""

import ast
import os
import subprocess
import sys

MARKER = "encoding-exempt"

# ANTI-VACUITY COVERAGE, DERIVED. Until 2026-09-06 this was `MIN_TRACKED_FILES`,
# a hand-typed floor.
#
# Without SOME such guard, `git ls-files` failing, a checkout with no git
# available, or a run from outside the repo all produce an empty file set, and
# the gate prints "0 tracked Python files scanned, 0 violations" and EXITS 0 -- a
# green indistinguishable from no gate at all. That is the class the 2026-07-28
# council packet found in all four preservation gates (F1).
#
# ⛔ THE FLOOR WAS NOT DOING THAT JOB, AND ITS OWN COMMENT SAID SO WITHOUT ANYONE
# READING IT. The block here declared "EXACT, NOT SLACK" and quoted the rule --
#
#     "A floor with slack is a floor with a hole exactly the size of the slack,
#      and the hole admits precisely the move the assertion exists to forbid."
#
# -- while the constant read 102 against a live tree of 147. FORTY-FIVE files of
# slack, in the paragraph asserting there was none. It also stated three
# different numbers: "Measured 2026-07-28: 96", then "50 rather than 96", then
# 102. A number nobody has to restate is a number nobody rechecks, and this one
# had drifted in prose AND in value.
#
# ⭐ SO IT IS DERIVED NOW, AND FROM A DIFFERENT ORACLE THAN THE ONE IT GUARDS --
# that distinction is the whole design. The subject is enumerated from the INDEX
# (`git ls-files`); the expectation is enumerated from the COMMIT TREE
# (`git ls-tree -r HEAD`). Deriving it from `git ls-files` would agree with any
# breakage, which is worse than a stale number because it looks maintained.
# (`check_lane_coverage.py` derives ITS floor from `git ls-files` for exactly the
# mirrored reason: its subject discovery is a filesystem glob. Same principle,
# opposite direction.)
#
# ⛔ A FILESYSTEM WALK IS NOT THE INDEPENDENT ORACLE, AND THAT WAS MEASURED
# RATHER THAN ASSUMED: `rglob("*.py")` in this repo returns 10,334 paths against
# 324 tracked, 3,172 of them under `.venv/`. Filtering it back down means reading
# `.gitignore` -- git again, so the circularity returns through the filter.
#
# WHAT IT ASSERTS: every `.py` the COMMIT TREE holds (minus the frozen ports) was
# actually opened and scanned. Not a count -- the SET, so it names what went
# unscanned. This is strictly what the old comment said the floor was for:
# "violations inside files the scan never opened are simply not reported."
#
# ⚠️ AND IT MUST NOT RED ON A DIRTY TREE, because a false red is the fastest way
# to get a gate weakened until it stops speaking. Index and tree legitimately
# differ while work is in progress, so an absence git itself explains -- a staged
# or unstaged DELETION -- is accepted. ⛔ NOT via a tolerance: a tolerance is an
# off switch, and would be satisfied by the very subset this guard exists to
# catch. Each absence is explained BY NAME or it is a finding.


def tree_python(repo_root):
    """The same subject set, enumerated from the COMMIT TREE, not the index.

    The independent oracle. A pathspec typo, a wrong working directory or a
    submodule boundary hits one enumeration and not the other; both fail
    together only when git itself is unavailable, which the empty-set guard in
    main() catches on its own.

    Returns None when git cannot answer, which is a REFUSAL upstream and never
    an empty expectation -- a guard that expects nothing is satisfied by
    anything.
    """
    try:
        out = subprocess.run(
            ["git", "-C", repo_root, "ls-tree", "-r", "--name-only", "HEAD"],
            capture_output=True, check=True,
        ).stdout.decode("utf-8")
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None
    return {rel.strip() for rel in out.splitlines()
            if rel.strip().endswith(".py")
            and not rel.strip().startswith(FROZEN_PREFIXES)}


def explained_absences(repo_root):
    """Paths git itself reports as deleted, staged or not.

    A working clone mid-edit legitimately has index != tree. Asking git which
    absences it already knows about keeps this guard exact on a clean checkout
    (CI, where both sets are empty) without redding on every developer who has
    staged a deletion.
    """
    out = set()
    for cmd in (["ls-files", "--deleted"],
                ["diff", "--cached", "--diff-filter=D", "--name-only"]):
        try:
            r = subprocess.run(["git", "-C", repo_root] + cmd,
                               capture_output=True, check=True)
            out |= {l.strip() for l in r.stdout.decode("utf-8").splitlines()
                    if l.strip()}
        except (subprocess.CalledProcessError, FileNotFoundError):
            continue
    return out


def coverage_findings(expected, scanned, explained):
    """Files the commit tree holds that the scan never opened, minus the
    absences git explains. Pure over three sets so the self-test can drive it."""
    missing = set(expected) - set(scanned)
    return sorted(missing - set(explained))


# Ports FROZEN at tag five-port-parity (POLICY.md). Not swept: honoring the tag
# outranks platform hygiene in code that is not built here.
FROZEN_PREFIXES = ("jas/", "jas_ocaml/")

# See the blind-spot section: these owners give `.open` a different meaning.
NON_FILE_OPEN_OWNERS = {
    "os", "webbrowser", "gzip", "bz2", "lzma", "zipfile", "tarfile",
    "shelve", "dbm", "sqlite3", "socket", "wave",
}

# The subprocess calls that can hand back `str`. A pipe decoded without a named
# encoding uses `locale.getpreferredencoding(False)` -- UTF-8 here, cp1252 on
# Windows -- so a lane emitting one non-ASCII byte mojibakes on exactly one
# platform. This gate's own blind-spot section called that shot in advance and
# the follow-up did not happen for eleven days; it happened on 2026-08-02 on the
# Windows lane, to three `paragraph_markers` vectors.
SUBPROCESS_TEXT_CALLS = {"run", "check_output", "Popen", "call", "check_call"}

# `check_output` and friends return BYTES by default. Only an explicit
# text/universal_newlines makes the pipe a decode, so those are the trigger --
# flagging every subprocess call would overcount, which is the same arithmetic
# error the binary-mode case (d) below already cost this gate once.
SUBPROCESS_TEXT_KWS = ("text", "universal_newlines")

MISSING_ENCODING = "missing encoding="
MISSING_NEWLINE = "missing newline="

# The half of a pipe this gate could not see until 2026-08-06.
#
# `encoding="utf-8"` tells the PARENT how to decode. It says nothing about how
# the CHILD encodes, and a Python child writing to a pipe encodes with the
# LOCALE codec -- cp1252 on Windows. So a call that satisfies the arm above can
# still mojibake, and the way it fails is the worst shape found this fortnight:
# the parent's decode raises inside subprocess's internal reader THREAD, the
# traceback is swallowed, `communicate()` returns None for stdout, and `run()`
# hands back returncode 0. rc says success, stderr is empty, stdout is None,
# and the crash lands several frames later as a TypeError.
#
# That took main's Windows CI job red for four consecutive runs on 2026-08-05
# while both seats reported green from machines that happened to have
# PYTHONIOENCODING set. Only a Python child is watched: `git`, `cargo` and
# `swift` do not consult PYTHONIOENCODING, and flagging them would be the same
# overcount the binary-mode case already cost this gate once.
UNFORCED_CHILD_ENCODING = "child encoding not forced (PYTHONIOENCODING)"

# What forcing looks like. Matched as TEXT rather than by interpreting the
# `env=` expression, because the shapes people actually write are
# `{**os.environ, ...}`, `dict(os.environ, ...)` and a name bound earlier --
# and an evaluator that understood only the first would pass the other two
# silently.
#
# Searched over the ENCLOSING FUNCTION, not the call. The first version of this
# arm searched the call's own source segment and immediately red-flagged both
# already-correct sites in this repo, because both build the env on a previous
# line. The comment above this one already listed "a prebuilt name" as a shape
# that occurs, and the implementation still could not see it -- an instrument
# narrower than the question it was written to ask, one paragraph after naming
# the question. Widening trades a theoretical false GREEN (a function that
# mentions the variable for an unrelated reason) for the false REDS that make a
# gate get switched off.
CHILD_ENCODING_VAR = "PYTHONIOENCODING"


class Violation:
    def __init__(self, path, line, kind, what):
        self.path = path
        self.line = line
        self.kind = kind
        self.what = what

    def __repr__(self):
        return f"{self.path}:{self.line}  {self.kind}  ({self.what})"

    def key(self):
        return (self.path, self.line, self.kind)


#: These open a file too, in BINARY unless told otherwise, and take the mode
#: first (after `max_size` for the spooled one).
TEMPFILE_CALLS = {"NamedTemporaryFile": 0, "TemporaryFile": 0, "SpooledTemporaryFile": 1}


def _mode_of(call, at=1, default="r"):
    """The mode string of an open() call; 'r' when absent (Python's default).

    A non-constant mode returns None, which the caller treats as TEXT -- the
    conservative reading, since a text open is the one that needs an encoding.
    """
    if len(call.args) > at:
        arg = call.args[at]
        if isinstance(arg, ast.Constant) and isinstance(arg.value, str):
            return arg.value
        return None
    for kw in call.keywords:
        if kw.arg == "mode":
            if isinstance(kw.value, ast.Constant) and isinstance(kw.value.value, str):
                return kw.value.value
            return None
    return default


def _kwnames(call):
    return {kw.arg for kw in call.keywords if kw.arg}


def _classify(call):
    """('open' | 'read_text' | 'write_text' | None, owner_name_or_None)."""
    f = call.func
    if isinstance(f, ast.Name):
        if f.id in TEMPFILE_CALLS:
            return "tempfile", f.id
        return ("open", None) if f.id == "open" else (None, None)
    if isinstance(f, ast.Attribute):
        owner = f.value.id if isinstance(f.value, ast.Name) else None
        if f.attr in ("read_text", "write_text"):
            return f.attr, owner
        if f.attr in TEMPFILE_CALLS:
            return "tempfile", f.attr
        if owner == "subprocess" and f.attr in SUBPROCESS_TEXT_CALLS:
            return "subprocess", f.attr
        # Deliberately NOT flagged -- see the blind-spot section.
        return None, owner
    return None, None


def _spawns_python(call):
    """Does this call launch a PYTHON child (`sys.executable`)?

    Walks the whole first argument rather than checking element [0], because
    the argv list is often built by concatenation (`[sys.executable, x] + args`)
    and a positional check would miss every one of those.
    """
    if not call.args:
        return False
    for node in ast.walk(call.args[0]):
        if (isinstance(node, ast.Attribute) and node.attr == "executable"
                and isinstance(node.value, ast.Name) and node.value.id == "sys"):
            return True
    return False


def _forcing_scope(src, tree, call):
    """Source text in which forcing the child's encoding counts as done.

    The innermost enclosing function, or the whole module when the call sits at
    module level. See CHILD_ENCODING_VAR for why this is not the call itself.
    """
    best = None
    for node in ast.walk(tree):
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        end = getattr(node, "end_lineno", None)
        if end is None or not (node.lineno <= call.lineno <= end):
            continue
        # Innermost wins: a nested helper is a tighter scope than its parent.
        if best is None or node.lineno > best.lineno:
            best = node
    if best is None:
        return src
    return ast.get_source_segment(src, best) or src


def scan(sources):
    """Find violations in {path: source_text}. Injectable so the self-test can
    drive a fake corpus rather than the real tree."""
    out = []
    for path in sorted(sources):
        if path.replace(os.sep, "/").startswith(FROZEN_PREFIXES):
            continue
        src = sources[path]
        try:
            tree = ast.parse(src)
        except SyntaxError:
            continue
        lines = src.splitlines()

        def exempt(lineno):
            return 1 <= lineno <= len(lines) and MARKER in lines[lineno - 1]

        for node in ast.walk(tree):
            if not isinstance(node, ast.Call):
                continue
            kind, owner = _classify(node)
            if kind is None:
                continue
            if kind == "subprocess":
                if exempt(node.lineno):
                    continue
                kws = _kwnames(node)
                # A pipe is only a DECODE when something asks for str.
                if not any(k in kws for k in SUBPROCESS_TEXT_KWS):
                    continue
                if "encoding" not in kws:
                    out.append(Violation(path, node.lineno, MISSING_ENCODING,
                                         f"subprocess.{owner}()"))
                elif _spawns_python(node):
                    # The parent decodes correctly; does the CHILD encode that
                    # way? Only asked when `encoding=` is already present,
                    # because otherwise the call is reported once above and two
                    # findings for one line would double-count the class.
                    seg = _forcing_scope(src, tree, node)
                    if CHILD_ENCODING_VAR not in seg:
                        out.append(Violation(path, node.lineno,
                                             UNFORCED_CHILD_ENCODING,
                                             f"subprocess.{owner}([sys.executable, ...])"))
                continue
            if kind in ("open", "tempfile"):
                if owner in NON_FILE_OPEN_OWNERS:
                    continue
                what = f"{owner}()" if kind == "tempfile" else "open()"
                mode = _mode_of(node, TEMPFILE_CALLS[owner], "w+b") if kind == "tempfile" else _mode_of(node)
                if mode is not None and "b" in mode:
                    continue  # binary: encoding/newline correctly absent
                kws = _kwnames(node)
                writing = mode is None or any(c in mode for c in ("w", "a", "x", "+"))
                if exempt(node.lineno):
                    continue
                if "encoding" not in kws:
                    out.append(Violation(path, node.lineno, MISSING_ENCODING, what))
                if writing and mode is not None and "newline" not in kws:
                    out.append(Violation(path, node.lineno, MISSING_NEWLINE, what))
            else:
                if exempt(node.lineno):
                    continue
                kws = _kwnames(node)
                if "encoding" not in kws:
                    out.append(Violation(path, node.lineno, MISSING_ENCODING, f"Path.{kind}()"))
                if kind == "write_text" and "newline" not in kws:
                    out.append(Violation(path, node.lineno, MISSING_NEWLINE, f"Path.{kind}()"))
    return out


def tracked_python(repo_root):
    """git-tracked *.py -- the honest definition of what this project authors."""
    try:
        out = subprocess.run(
            ["git", "-C", repo_root, "ls-files", "*.py"],
            capture_output=True, check=True,
        ).stdout.decode("utf-8")
    except (subprocess.CalledProcessError, FileNotFoundError):
        return {}
    sources = {}
    for rel in out.splitlines():
        rel = rel.strip()
        if not rel:
            continue
        if rel.startswith(FROZEN_PREFIXES):
            continue
        full = os.path.join(repo_root, rel)
        try:
            with open(full, "r", encoding="utf-8") as fh:  # encoding-exempt: this gate reads UTF-8 by definition
                sources[rel] = fh.read()
        except (OSError, UnicodeDecodeError):
            continue
    return sources


def self_test():
    """Prove the gate goes RED on each class it claims to cover.

    A gate is trusted for its red, not its green: one that can only pass is
    indistinguishable from no gate at all. Every case here is a class this
    check has to get right, including the two that made the hand-counts wrong.
    """
    corpus = {
        # (a) the default-mode bare open -- loader.py:82's exact shape
        "a.py": "with open(p) as f:\n    pass\n",
        # (b) explicit text read
        "b.py": 'open(p, "r")\n',
        # (c) a text write is TWO violations, encoding and newline
        "c.py": 'open(p, "w")\n',
        # (d) BINARY IS NOT A VIOLATION. This is the case that made a grep
        #     census overcount by 4 and report 73 where the truth was 69.
        "d.py": 'open(p, "rb")\nopen(p, "wb")\n',
        # (e) encoding present, newline missing -- the write half alone
        "e.py": 'open(p, "w", encoding="utf-8")\n',
        # (f) pathlib read -- invisible to a grep for "open("
        "f.py": "Path(p).read_text()\n",
        # (g) pathlib write -- two violations, same as (c)
        "g.py": "Path(p).write_text(s)\n",
        # (h) attribute opens with other semantics are NOT violations
        "h.py": "os.open(p, flags)\ngzip.open(p)\n",
        # (j) SUBPROCESS TEXT PIPES -- the class this gate named in its own
        #     blind-spot section as "the largest thing the gate misses", left
        #     for a follow-up that did not happen for eleven days. It happened
        #     on the Windows lane instead, to three paragraph_markers vectors.
        "sub_text.py": "subprocess.run(cmd, capture_output=True, text=True)\n",
        # (k) universal_newlines is text=True's older spelling and decodes the
        #     same way. A gate watching only `text=` would miss every legacy
        #     call site, which is how a rename hides a class.
        "sub_univ.py": "subprocess.check_output(cmd, universal_newlines=True)\n",
        # (l) A PIPE THAT NAMES ITS ENCODING IS CLEAN.
        "sub_named.py": 'subprocess.run(cmd, text=True, encoding="utf-8")\n',
        # (m) A PYTHON CHILD WHOSE OWN ENCODING IS NOT FORCED. The parent
        #     decodes as utf-8 and the child encodes with the locale codec, so
        #     this passes the arm above and still mojibakes. It is the shape
        #     that took main's Windows CI red for four runs.
        "spawn_unforced.py":
            'subprocess.run([sys.executable, "x.py"], capture_output=True,\n'
            '               text=True, encoding="utf-8")\n',
        # (n) FORCED IS CLEAN. Asserted so the rule cannot be "always red on a
        #     python child", which would be unfixable and therefore ignored.
        "spawn_forced.py":
            'subprocess.run([sys.executable, "x.py"], capture_output=True,\n'
            '               text=True, encoding="utf-8",\n'
            '               env={**os.environ, "PYTHONIOENCODING": "utf-8"})\n',
        # (o) THE ARGV IS OFTEN BUILT BY CONCATENATION. A check that looked at
        #     element [0] of the list would miss every call of this shape --
        #     cross_language_workspace.py is written exactly like this.
        "spawn_concat.py":
            'subprocess.run([sys.executable, "x.py"] + args, capture_output=True,\n'
            '               text=True, encoding="utf-8")\n',
        # (p) A NON-PYTHON CHILD IS NOT A VIOLATION. git, cargo and swift do
        #     not consult PYTHONIOENCODING; flagging them would be the same
        #     overcount case (d) already cost this gate once.
        "spawn_git.py":
            'subprocess.run(["git", "status"], capture_output=True,\n'
            '               text=True, encoding="utf-8")\n',
        # (q) THE ENV BUILT ON AN EARLIER LINE. This is the shape BOTH correct
        #     sites in this repo use, and the first version of this arm flagged
        #     both of them because it searched only the call's own source. The
        #     case exists so that narrowing it again reds here.
        "spawn_prebuilt.py":
            'def go():\n'
            '    env = dict(os.environ, PYTHONIOENCODING="utf-8")\n'
            '    return subprocess.run([sys.executable, "x.py"],\n'
            '                          capture_output=True, text=True,\n'
            '                          encoding="utf-8", env=env)\n',
        # (r) THE SCOPE IS THE FUNCTION, NOT THE FILE. One forced call and one
        #     unforced call in the same module must produce EXACTLY ONE
        #     violation -- if the scope widened to the whole file, the forced
        #     function would vouch for the unforced one and this case would go
        #     silent.
        "spawn_two_fns.py":
            'def forced():\n'
            '    env = dict(os.environ, PYTHONIOENCODING="utf-8")\n'
            '    return subprocess.run([sys.executable, "a.py"],\n'
            '                          capture_output=True, text=True,\n'
            '                          encoding="utf-8", env=env)\n'
            'def unforced():\n'
            '    return subprocess.run([sys.executable, "b.py"],\n'
            '                          capture_output=True, text=True,\n'
            '                          encoding="utf-8")\n',
        # (m) BYTES ARE NOT A VIOLATION -- `check_output` returns bytes unless
        #     something asks for str. Flagging every subprocess call would
        #     overcount by exactly the arithmetic error case (d) already cost
        #     this gate once, in the other direction.
        "sub_bytes.py": "subprocess.run(cmd, capture_output=True)\n"
                        "subprocess.check_output(cmd)\n",
        # (i) a call SPLIT ACROSS LINES is still caught. This is precisely
        #     what a line-oriented grep cannot see, and why this walks the AST.
        "i.py": "open(\n    p,\n    'w',\n)\n",
        # A TEMPORARY FILE in text mode is an open like any other; its mode is
        # binary unless it says so.
        "tmp_text.py": 'with tempfile.NamedTemporaryFile(\n    mode="w", suffix=".svg"\n) as t: pass\n',
        "tmp_bare.py": 'TemporaryFile("w+")\n',
        "tmp_spool.py": 'tempfile.SpooledTemporaryFile(100, "w")\n',
        "tmp_named.py": 'tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="")\n',
        "tmp_bytes.py": 'tempfile.NamedTemporaryFile()\ntempfile.SpooledTemporaryFile(100)\n',
        # (j) fully correct code is silent
        "j.py": 'open(p, "w", encoding="utf-8", newline="")\n'
                'Path(p).read_text(encoding="utf-8")\n',
        # (k) the line marker suppresses just that line
        "k.py": "open(p)  # encoding-exempt: reason\n",
        # (l) FROZEN ports are out of scope even though they carry the defect
        "jas/x.py": "open(p)\n",
        "jas_ocaml/y.py": "open(p)\n",
    }
    v = scan(corpus)
    got = {}
    for viol in v:
        got.setdefault(viol.path, []).append(viol.kind)

    expected = {
        "a.py": [MISSING_ENCODING],
        "b.py": [MISSING_ENCODING],
        "c.py": [MISSING_ENCODING, MISSING_NEWLINE],
        "e.py": [MISSING_NEWLINE],
        "f.py": [MISSING_ENCODING],
        "g.py": [MISSING_ENCODING, MISSING_NEWLINE],
        "i.py": [MISSING_ENCODING, MISSING_NEWLINE],
        "tmp_text.py": [MISSING_ENCODING, MISSING_NEWLINE],
        "tmp_bare.py": [MISSING_ENCODING, MISSING_NEWLINE],
        "tmp_spool.py": [MISSING_ENCODING, MISSING_NEWLINE],
        # The child-encoding arm. Only the two unforced python spawns fire:
        # spawn_forced.py names the variable and spawn_git.py is not a python
        # child. Neither carries a newline= duty, because a pipe is not a file.
        "spawn_unforced.py": [UNFORCED_CHILD_ENCODING],
        "spawn_concat.py": [UNFORCED_CHILD_ENCODING],
        "spawn_two_fns.py": [UNFORCED_CHILD_ENCODING],
        # The subprocess arm. Both decoding spellings must fire; neither
        # carries a newline= duty, because a pipe is not a file.
        "sub_text.py": [MISSING_ENCODING],
        "sub_univ.py": [MISSING_ENCODING],
    }
    silent = ["d.py", "h.py", "j.py", "k.py", "jas/x.py", "jas_ocaml/y.py",
              # A pipe that names its encoding, and pipes that stay BYTES.
              "sub_named.py", "sub_bytes.py", "tmp_named.py", "tmp_bytes.py"]

    failures = []
    for path, kinds in expected.items():
        if sorted(got.get(path, [])) != sorted(kinds):
            failures.append(f"  {path}: expected {sorted(kinds)}, got {sorted(got.get(path, []))}")
    for path in silent:
        if got.get(path):
            failures.append(f"  {path}: expected NO violation, got {got[path]}")

    # THE COVERAGE GUARD is itself a class this gate has to get right: a run
    # that scanned nothing must not read as a run that found nothing. Driven
    # through `coverage_findings` itself -- an arm that recomputed the answer
    # beside it would agree with a broken implementation.
    #
    # ⭐ POSITIVE CONTROL FIRST, and it asserts the guard can SAY YES: a check
    # that only ever reds is as useless as one that only ever passes.
    cov = [
        # (label, expected, scanned, explained, want)
        ("everything scanned",      {"a.py", "b.py"}, {"a.py", "b.py"}, set(), []),
        ("nothing scanned at all",  {"a.py", "b.py"}, set(),            set(), ["a.py", "b.py"]),
        ("one file went unopened",  {"a.py", "b.py"}, {"a.py"},         set(), ["b.py"]),
        # A DIRTY TREE MUST NOT RED. git already knows about the deletion.
        ("a staged deletion is explained",
                                    {"a.py", "b.py"}, {"a.py"},   {"b.py"}, []),
        # ...but an explanation for one absence must not cover a DIFFERENT one.
        ("an unrelated deletion explains nothing",
                                    {"a.py", "b.py"}, {"a.py"},   {"c.py"}, ["b.py"]),
        # The scan seeing MORE than the tree (a staged addition) is not a gap.
        ("a staged addition is not a gap",
                                    {"a.py"}, {"a.py", "new.py"},  set(), []),
    ]
    for label, exp, scanned, expl, want in cov:
        got_cov = coverage_findings(exp, scanned, expl)
        if got_cov != want:
            failures.append(f"  coverage/{label}: expected {want}, got {got_cov}")

    # ⛔ AND THE ORACLE MUST BE REAL, not merely callable. This is the arm the
    # old hand-typed floor could never have: it proves the INDEPENDENT
    # enumeration actually resolves against this repo and agrees with the one it
    # guards. A `tree_python` that quietly returned an empty set would satisfy
    # every arm above -- an expectation of nothing is satisfied by anything.
    _root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
    _tree = tree_python(_root)
    if _tree is None:
        failures.append("  coverage/oracle: tree_python() could not reach git")
    elif not _tree:
        failures.append("  coverage/oracle: tree_python() returned an EMPTY set, "
                        "which would make this guard vacuous")
    else:
        _scanned = set(tracked_python(_root))
        _gap = coverage_findings(_tree, _scanned, explained_absences(_root))
        if _gap:
            failures.append(f"  coverage/oracle: the live tree disagrees: {_gap[:3]}")

    if failures:
        print("SELF-TEST FAILED -- the gate does not detect what it claims:")
        print("\n".join(failures))
        return 1
    print(f"self-test: {len(expected)} fail-classes detected, "
          f"{len(silent)} silent-classes clean, {len(cov)} coverage arms plus a "
          f"live-oracle arm over {len(_tree or ())} tree-enumerated file(s) "
          f"-- gate proven RED where it must be.")
    return 0


def main():
    if "--self-test" in sys.argv:
        return self_test()

    repo_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
    sources = tracked_python(repo_root)

    # Assert the scan happened at all, BEFORE trusting its silence.
    #
    # The empty case first, because it is the one where the independent oracle
    # is unavailable too: if git is gone, BOTH enumerations are empty and they
    # would agree with each other about nothing.
    expected = tree_python(repo_root)
    if expected is None or not expected:
        print("ERROR: could not enumerate the commit tree, so there is nothing to "
              "check the scan against.", file=sys.stderr)
        print(file=sys.stderr)
        print("This is a REFUSAL, not a pass. A coverage guard that expects "
              "nothing is satisfied by anything. Likely causes:", file=sys.stderr)
        print("  * git is unavailable, or this is not a git checkout", file=sys.stderr)
        print("  * run from outside the repository", file=sys.stderr)
        print("  * a shallow or partial checkout with no HEAD", file=sys.stderr)
        return 1

    gaps = coverage_findings(expected, set(sources), explained_absences(repo_root))
    if gaps:
        print(f"ERROR: {len(gaps)} file(s) tracked in the commit tree were never "
              f"opened by this scan, of {len(expected)} expected.", file=sys.stderr)
        print(file=sys.stderr)
        for rel in gaps[:20]:
            print(f"  {rel}", file=sys.stderr)
        if len(gaps) > 20:
            print(f"  ... and {len(gaps) - 20} more", file=sys.stderr)
        print(file=sys.stderr)
        print("This is not a pass. Violations inside files the scan never opened", file=sys.stderr)
        print("are simply not reported, so an unscanned file is a silent hole.", file=sys.stderr)
        print("Causes, in the order worth checking:", file=sys.stderr)
        print("  * the file is not valid UTF-8, so tracked_python() skipped it", file=sys.stderr)
        print("  * `git ls-files` returned a subset (pathspec, cwd, submodule)", file=sys.stderr)
        print("  * the file was deleted without git being told", file=sys.stderr)
        return 1

    violations = scan(sources)

    if not violations:
        print(f"encoding hygiene: {len(sources)} tracked Python files scanned, "
              f"0 violations (frozen ports excluded by policy).")
        return 0

    enc = [v for v in violations if v.kind == MISSING_ENCODING]
    nl = [v for v in violations if v.kind == MISSING_NEWLINE]
    print(f"ERROR: {len(violations)} encoding-hygiene violations "
          f"({len(enc)} missing encoding=, {len(nl)} missing newline=) "
          f"across {len(sources)} tracked Python files.", file=sys.stderr)
    print(file=sys.stderr)
    for v in violations:
        print(f"  {v.path}:{v.line}  {v.kind}  ({v.what})", file=sys.stderr)
    print(file=sys.stderr)
    print("A bare open() uses the LOCALE codec, which is cp1252 on Windows and", file=sys.stderr)
    print("mis-decodes the spec's em-dash / section-sign / ellipsis. A text-mode", file=sys.stderr)
    print("write without newline=\"\" emits CRLF into byte-compared goldens.", file=sys.stderr)
    print("Add encoding=\"utf-8\", and newline=\"\" on writes. If an explicit", file=sys.stderr)
    print(f"encoding is genuinely wrong, mark the line `{MARKER}: <why>`.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
