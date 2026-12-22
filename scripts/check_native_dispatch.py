#!/usr/bin/env python3
"""CI gate: native action dispatch by name (G11 / row 406).

WHY THIS EXISTS
---------------
Twice a native shell ran its own copy of an `actions.yaml` action, dispatched
by the action's name, where the YAML should have run (rows 398 and 399). The
action corpus cannot see that, because it drives the YAML directly.

A one-time census read every such site across Swift and Rust and recorded each
`(file, action)` pair in `scripts/native_dispatch_allowlist.json` with its site
count, classification (`Y`, `J`, `E`, `OUT`), and one-line reason. This gate
re-derives that census from the live sources and compares it pair for pair
against the allowlist so the next native copy is named by CI.

THE CENSUS (re-derived on every run; nothing is hand-typed)
-----------------------------------------------------------
1. ACTIONS: keys of `workspace/actions.yaml` (`actions:` map) whose value is a
   mapping with a non-empty `effects:` list.
2. FILES: `git ls-files -z JasSwift/Sources JasSwift/App jas_dioxus/src` split
   on NUL (so non-ASCII paths are read as themselves), ending `.swift` or `.rs`,
   excluding any path containing `/Tests/`. In a Rust file, a line matching
   `^\\s*#\\[cfg\\(test\\)\\]` whose next item (past blank, `#[...]` and `//`
   lines) opens an inline module (`mod NAME {`) starts a skipped block ending
   at the first later line that, after `rstrip()`, equals that `mod` line's
   indentation plus `}`; each skipped line enters `code_lines` as `""` so
   indices and the 400-line subject window keep their meaning. A `#[cfg(test)]`
   on anything else skips nothing. An unclosed test module is a violation.
3. SITES: each line is cut at its first `//`. In what remains, a string literal
   `"x"` (`x` matching `[a-z][a-z0-9_.]*`) naming an ACTION is a site in one of
   three forms:
     * Swift `case`: `case` occurs earlier on the line with no `:` after it;
     * Rust arm: the literal is followed by optional `| "..."` alternatives and
       then `=>`, or preceded on its line only by `"..." |` alternatives with
       `=>` after it;
     * either language: `== "x"`.
4. SUBJECT:
     * for `case`, the expression of the nearest `switch <subject> {` at or
       above the line (at most 400 lines up);
     * for an arm, the nearest `match <subject> {` at or above the line (at
       most 400 lines up);
     * for `==`, the identifier path just left of `==`
       (`[A-Za-z_][A-Za-z0-9_.()]*`).
     * None found: `?SUBJECT` (never dropped; always counted).
5. WATCHED SUBJECTS: a site counts only if its subject is one of `cmd`,
   `action`, `name`, `actionName`, `cmd.action`, `cmd.action.as_str()`,
   `resolved.action`, or `?SUBJECT`.
6. EXEMPTION: a counted site whose subject is not `?SUBJECT` is EXEMPT when one
   of its action's effect verbs is in its port's `not_run` map in
   `test_fixtures/unknown_effect/shipped_verbs.json` (`.swift` reads `swift`;
   `.rs` reads `web` and `engine`). A `?SUBJECT` site is never exempt.

BLIND SPOTS (what this gate does not see)
-----------------------------------------
* Dispatch through a subject outside the watched set in (5).
* An action name constructed at run time (not a string literal).
* An action name on a match-arm line with no `=>` (the earlier lines of a
  multi-line or-pattern).
* A list of names tested by membership (`names.contains(name)`).
* A test module's end is found by layout (matching indentation plus `}`),
  which rustfmt writes and CI does not enforce.
* Whether a `Y` site genuinely runs the YAML (a class is a reader's word,
  checked by nobody).

FLOOR
-----
0 allowlist rows (`floor: the allowlist has 0 rows`) or 0 census sites
(`floor: the census found 0 sites`) is a violation.

Usage:
    python scripts/check_native_dispatch.py              # run the gate
    python scripts/check_native_dispatch.py --self-test  # run self-test arms
    python scripts/check_native_dispatch.py --root DIR   # scan an alternate tree
"""

from __future__ import annotations

import argparse
import contextlib
import io
import json
import re
import subprocess
import sys
import tempfile
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent

WATCHED_SUBJECTS = frozenset({
    "cmd",
    "action",
    "name",
    "actionName",
    "cmd.action",
    "cmd.action.as_str()",
    "resolved.action",
    "?SUBJECT",
})

VALID_CLASSES = frozenset({"Y", "J", "E", "OUT"})

CFG_TEST_RE = re.compile(r"^\s*#\[cfg\(test\)\]")
INLINE_MOD_RE = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_]\w*\s*\{")
STR_LIT_RE = re.compile(r'"([a-z][a-z0-9_.]*)"')
EQ_BEFORE_RE = re.compile(r"(?<![!=<>])==\s*$")
EQ_SUBJ_RE = re.compile(r"([A-Za-z_][A-Za-z0-9_.()]*)\s*$")
SWIFT_CASE_RE = re.compile(r"\bcase\b")
RUST_ARM_AFTER_RE = re.compile(r'^(?:\s*\|\s*"[^"]*")*\s*=>')
RUST_ARM_BEFORE_RE = re.compile(r'^\s*(?:"[^"]*"\s*\|\s*)*$')
SWITCH_RE = re.compile(r"\bswitch\s+(.+?)\s*\{")
MATCH_RE = re.compile(r"\bmatch\s+(.+?)\s*\{")

BLIND_SPOTS_NOTE = (
    "blind spots: dispatch through a subject outside the watched set, "
    "an action name built at run time, "
    "an action name on a match-arm line with no `=>` (the earlier lines of a multi-line or-pattern), "
    "a list of names tested by membership (`names.contains(name)`), "
    "a test module's end found by layout (which rustfmt writes and CI does not enforce), "
    "and whether a Y site really runs the YAML (a class is a reader's word, checked by nobody)"
)


@dataclass
class CensusResult:
    counts: Counter[tuple[str, str]]
    named_sites: int
    unknown_subject_sites: int
    exempt_sites: int
    unclosed_test_mods: list[str] = field(default_factory=list)

    @property
    def total_sites(self) -> int:
        return self.named_sites + self.unknown_subject_sites


def extract_verbs(effects: object) -> set[str]:
    """Extract effect verbs recursively from an `effects:` list."""
    verbs: set[str] = set()
    if not isinstance(effects, list):
        return verbs
    for item in effects:
        if isinstance(item, str):
            verbs.add(item)
        elif isinstance(item, dict):
            for key, val in item.items():
                if key != "as":
                    verbs.add(key)
                if isinstance(val, dict):
                    for subkey in ("then", "else", "do", "effects"):
                        sub = val.get(subkey)
                        if isinstance(sub, list):
                            verbs.update(extract_verbs(sub))
    return verbs


def load_actions(root: Path) -> dict[str, set[str]]:
    """Return `{action_name: verbs}` for actions with a non-empty `effects:`."""
    actions_path = root / "workspace" / "actions.yaml"
    data = yaml.safe_load(actions_path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or not isinstance(data.get("actions"), dict):
        raise RuntimeError("workspace/actions.yaml has no `actions:` mapping")
    out: dict[str, set[str]] = {}
    for name, body in data["actions"].items():
        if isinstance(body, dict) and body.get("effects"):
            out[name] = extract_verbs(body["effects"])
    if not out:
        raise RuntimeError("workspace/actions.yaml yielded 0 actions with effects")
    return out


def load_not_run(root: Path) -> tuple[set[str], set[str]]:
    """Return `(swift_not_run, rust_not_run)` from `shipped_verbs.json`."""
    sv_path = root / "test_fixtures" / "unknown_effect" / "shipped_verbs.json"
    data = json.loads(sv_path.read_text(encoding="utf-8"))
    not_run = data["not_run"]
    swift_nr = set(not_run["swift"].keys())
    rust_nr = set(not_run["web"].keys()) | set(not_run["engine"].keys())
    return swift_nr, rust_nr


def discover_files(root: Path) -> list[str]:
    """Return tracked Swift and Rust source paths (POSIX) in scope via git."""
    proc = subprocess.run(
        ["git", "ls-files", "-z", "JasSwift/Sources", "JasSwift/App", "jas_dioxus/src"],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    files = [
        p for p in proc.stdout.split("\0")
        if p.endswith((".swift", ".rs")) and "/Tests/" not in p
    ]
    if not files:
        raise RuntimeError("git ls-files returned 0 Swift/Rust files in scope")
    return files


def _resolve_subject(
    code_lines: list[str],
    idx: int,
    kind: str,
    eq_left: str | None = None,
) -> str:
    if kind == "==":
        assert eq_left is not None
        m = EQ_SUBJ_RE.search(eq_left)
        return m.group(1) if m else "?SUBJECT"
    pat = SWITCH_RE if kind == "case" else MATCH_RE
    start = max(0, idx - 400)
    for j in range(idx, start - 1, -1):
        m = pat.search(code_lines[j])
        if m:
            return m.group(1).strip()
    return "?SUBJECT"


def run_census(root: Path, rel_files: list[str] | None = None) -> CensusResult:
    """Derive the live native-dispatch census from `root`."""
    action_verbs = load_actions(root)
    swift_nr, rust_nr = load_not_run(root)
    files = discover_files(root) if rel_files is None else rel_files

    counts: Counter[tuple[str, str]] = Counter()
    named_sites = 0
    unknown_subject_sites = 0
    exempt_sites = 0
    unclosed_test_mods: list[str] = []

    for rel_path in files:
        is_swift = rel_path.endswith(".swift")
        full_path = root.joinpath(*rel_path.split("/"))
        raw_lines = full_path.read_text(encoding="utf-8").splitlines()

        code_lines: list[str] = []
        if is_swift:
            for line in raw_lines:
                code_lines.append(line.split("//", 1)[0])
        else:
            idx = 0
            n_lines = len(raw_lines)
            while idx < n_lines:
                line = raw_lines[idx]
                if CFG_TEST_RE.match(line):
                    j = idx + 1
                    while j < n_lines:
                        stripped = raw_lines[j].strip()
                        if (
                            not stripped
                            or stripped.startswith("#[")
                            or stripped.startswith("//")
                        ):
                            j += 1
                            continue
                        break
                    m_mod = INLINE_MOD_RE.match(raw_lines[j]) if j < n_lines else None
                    if m_mod:
                        close_target = m_mod.group(1) + "}"
                        k = j + 1
                        while k < n_lines and raw_lines[k].rstrip() != close_target:
                            k += 1
                        if k >= n_lines:
                            unclosed_test_mods.append(
                                f"unclosed test module: {rel_path}:{idx + 1} "
                                f"(no closing `{close_target}` at matching indentation)"
                            )
                            code_lines.extend([""] * (n_lines - idx))
                            break
                        code_lines.extend([""] * (k - idx + 1))
                        idx = k + 1
                        continue
                code_lines.append(line.split("//", 1)[0])
                idx += 1

        port_nr = swift_nr if is_swift else rust_nr

        for i, line in enumerate(code_lines):
            for m in STR_LIT_RE.finditer(line):
                act = m.group(1)
                if act not in action_verbs:
                    continue
                before = line[:m.start()]
                after = line[m.end():]
                kind: str | None = None
                eq_left: str | None = None

                m_eq = EQ_BEFORE_RE.search(before)
                if m_eq:
                    kind = "=="
                    eq_left = before[:m_eq.start()]
                elif is_swift:
                    m_case = SWIFT_CASE_RE.search(before)
                    if m_case and ":" not in before[m_case.end():]:
                        kind = "case"
                else:
                    if RUST_ARM_AFTER_RE.match(after):
                        kind = "arm"
                    elif RUST_ARM_BEFORE_RE.match(before) and "=>" in after:
                        kind = "arm"

                if kind is None:
                    continue

                subj = _resolve_subject(code_lines, i, kind, eq_left)
                if subj not in WATCHED_SUBJECTS:
                    continue

                if subj != "?SUBJECT":
                    if action_verbs[act] & port_nr:
                        exempt_sites += 1
                        continue
                    named_sites += 1
                else:
                    unknown_subject_sites += 1

                counts[(rel_path, act)] += 1

    return CensusResult(
        counts=counts,
        named_sites=named_sites,
        unknown_subject_sites=unknown_subject_sites,
        exempt_sites=exempt_sites,
        unclosed_test_mods=unclosed_test_mods,
    )


def verify_allowlist(
    census: CensusResult,
    allowlist_data: object,
) -> tuple[list[str], int]:
    """Compare `census` against `allowlist_data`. Returns `(violations, row_count)`."""
    violations: list[str] = []
    if not isinstance(allowlist_data, dict) or not isinstance(allowlist_data.get("rows"), list):
        return ["allowlist must be a JSON object with a `rows` list"], 0

    rows = allowlist_data["rows"]
    allowlist_map: dict[tuple[str, str], int] = {}

    for idx, row in enumerate(rows):
        if not isinstance(row, dict):
            violations.append(f"row[{idx}]: entry must be a JSON object")
            continue
        file_val = row.get("file")
        act_val = row.get("action")
        if not isinstance(file_val, str) or not file_val.strip():
            violations.append(f"row[{idx}]: missing non-empty `file`")
            continue
        if not isinstance(act_val, str) or not act_val.strip():
            violations.append(f"row[{idx}]: missing non-empty `action`")
            continue
        key = (file_val, act_val)

        if key in allowlist_map:
            violations.append(f"duplicate row: {file_val} :: {act_val}")
        else:
            sites_val = row.get("sites")
            if isinstance(sites_val, bool) or not isinstance(sites_val, int) or sites_val <= 0:
                violations.append(
                    f"invalid sites {sites_val!r}: {file_val} :: {act_val}"
                )
                allowlist_map[key] = -1
            else:
                allowlist_map[key] = sites_val

        cls_val = row.get("class")
        if not isinstance(cls_val, str) or cls_val not in VALID_CLASSES:
            violations.append(
                f"invalid class {cls_val!r}: {file_val} :: {act_val} "
                f"(expected one of {', '.join(sorted(VALID_CLASSES))})"
            )

        reason_val = row.get("reason")
        if not isinstance(reason_val, str) or not reason_val.strip():
            violations.append(f"empty reason: {file_val} :: {act_val}")

    for key in sorted(census.counts):
        file_val, act_val = key
        found = census.counts[key]
        if key not in allowlist_map:
            violations.append(
                f"unlisted: {file_val} :: {act_val} ({found} site(s))"
            )
        elif allowlist_map[key] != found and allowlist_map[key] >= 0:
            violations.append(
                f"site count mismatch: {file_val} :: {act_val} "
                f"(found {found}, allowlist has {allowlist_map[key]})"
            )

    for key in sorted(allowlist_map):
        if key not in census.counts:
            file_val, act_val = key
            violations.append(
                f"stale row: {file_val} :: {act_val} "
                f"(allowlist has {allowlist_map[key]} site(s), found 0)"
            )

    return violations, len(rows)


def check_repo(
    root: Path,
    rel_files: list[str] | None = None,
) -> tuple[list[str], CensusResult, int]:
    """Run the full census + allowlist check on `root`."""
    census = run_census(root, rel_files=rel_files)
    al_path = root / "scripts" / "native_dispatch_allowlist.json"
    al_data = json.loads(al_path.read_text(encoding="utf-8"))
    violations, row_count = verify_allowlist(census, al_data)
    violations.extend(census.unclosed_test_mods)
    if row_count == 0:
        violations.append("floor: the allowlist has 0 rows")
    if census.total_sites == 0:
        violations.append("floor: the census found 0 sites")
    return violations, census, row_count


def _copy_repo_slice(src_root: Path, dst_root: Path, rel_files: list[str]) -> None:
    """Copy the exact repo files needed by the gate into `dst_root`."""
    needed = [
        "workspace/actions.yaml",
        "test_fixtures/unknown_effect/shipped_verbs.json",
        "scripts/native_dispatch_allowlist.json",
        *rel_files,
    ]
    for rel in needed:
        src = src_root.joinpath(*rel.split("/"))
        dst = dst_root.joinpath(*rel.split("/"))
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(src.read_bytes())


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
    """Run each self-test arm on a scratch copy of the repo's own files."""
    rel_files = discover_files(REPO_ROOT)
    failures: list[str] = []
    ran: list[str] = []

    def check(cond: bool, label: str) -> None:
        ran.append(label)
        if not cond:
            failures.append(label)

    with tempfile.TemporaryDirectory(prefix="native-dispatch-selftest-") as td:
        tmp = Path(td)
        _copy_repo_slice(REPO_ROOT, tmp, rel_files)

        # Arm 1: unmodified scratch copy of the repo's own files passes.
        v_clean, c_clean, n_clean = check_repo(tmp, rel_files=rel_files)
        check(
            v_clean == [] and n_clean == len(c_clean.counts) and n_clean > 0,
            f"unmodified scratch copy passes (rows={n_clean}, sites={c_clean.total_sites}, violations={v_clean[:3]})",
        )

        # Arm 2: planted Rust arm `"invert_active_color" => {}` inside `match cmd {`
        # of `jas_dioxus/src/panels/swatches_panel.rs` is named as unlisted.
        swatches_rel = "jas_dioxus/src/panels/swatches_panel.rs"
        swatches_path = tmp.joinpath(*swatches_rel.split("/"))
        swatches_orig = swatches_path.read_text(encoding="utf-8")
        marker = "    match cmd {\n"
        assert marker in swatches_orig, "swatches_panel.rs missing `match cmd {`"
        try:
            swatches_path.write_text(
                swatches_orig.replace(
                    marker,
                    marker + '        "invert_active_color" => {},\n',
                    1,
                ),
                encoding="utf-8",
                newline="",
            )
            v_plant, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "unlisted" in msg
                    and swatches_rel in msg
                    and "invert_active_color" in msg
                    for msg in v_plant
                ),
                f"planted Rust arm in swatches_panel.rs is named as unlisted: {v_plant}",
            )
        finally:
            swatches_path.write_text(swatches_orig, encoding="utf-8", newline="")

        # Arm 3: deleted allowlist row is named as unlisted.
        al_path = tmp / "scripts" / "native_dispatch_allowlist.json"
        al_orig = al_path.read_text(encoding="utf-8")
        al_data = json.loads(al_orig)
        dropped = al_data["rows"][0]
        try:
            al_del = {"rows": al_data["rows"][1:]}
            al_path.write_text(
                json.dumps(al_del, indent=1) + "\n",
                encoding="utf-8",
                newline="",
            )
            v_del, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "unlisted" in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_del
                ),
                f"deleted allowlist row is named as unlisted: {v_del}",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arm 4: row whose site is removed is named as stale.
        bool_rel = "jas_dioxus/src/panels/boolean_panel.rs"
        bool_path = tmp.joinpath(*bool_rel.split("/"))
        bool_orig = bool_path.read_text(encoding="utf-8")
        bool_target = '        | "reset_boolean_panel" => {\n'
        assert bool_target in bool_orig, "boolean_panel.rs missing reset_boolean_panel arm"
        try:
            bool_path.write_text(
                bool_orig.replace(bool_target, "        => {\n", 1),
                encoding="utf-8",
                newline="",
            )
            v_stale, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "stale" in msg
                    and bool_rel in msg
                    and "reset_boolean_panel" in msg
                    for msg in v_stale
                ),
                f"removed site is named as stale: {v_stale}",
            )
        finally:
            bool_path.write_text(bool_orig, encoding="utf-8", newline="")

        # Arm 5: changed `sites` count is named.
        try:
            al_cnt = json.loads(al_orig)
            al_cnt["rows"][0]["sites"] = al_cnt["rows"][0]["sites"] + 1
            al_path.write_text(
                json.dumps(al_cnt, indent=1) + "\n",
                encoding="utf-8",
                newline="",
            )
            v_cnt, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "site count mismatch" in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_cnt
                ),
                f"changed sites count is named: {v_cnt}",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arm 6: class outside {Y, J, E, OUT} is named.
        try:
            al_cls = json.loads(al_orig)
            al_cls["rows"][0]["class"] = "Z"
            al_path.write_text(
                json.dumps(al_cls, indent=1) + "\n",
                encoding="utf-8",
                newline="",
            )
            v_cls, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "invalid class" in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_cls
                ),
                f"invalid class is named: {v_cls}",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arm 7: empty reason is named.
        try:
            al_rsn = json.loads(al_orig)
            al_rsn["rows"][0]["reason"] = "   "
            al_path.write_text(
                json.dumps(al_rsn, indent=1) + "\n",
                encoding="utf-8",
                newline="",
            )
            v_rsn, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "empty reason" in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_rsn
                ),
                f"empty reason is named: {v_rsn}",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arm 8: duplicate row is named.
        try:
            al_dup = json.loads(al_orig)
            al_dup["rows"].append(dict(al_dup["rows"][0]))
            al_path.write_text(
                json.dumps(al_dup, indent=1) + "\n",
                encoding="utf-8",
                newline="",
            )
            v_dup, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "duplicate row" in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_dup
                ),
                f"duplicate row is named: {v_dup}",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arms 9-12: Rust `#[cfg(test)]` skipping and unclosed test module check.
        plant_rel = "jas_dioxus/src/zz_native_dispatch_plant.rs"
        plant_path = tmp.joinpath(*plant_rel.split("/"))
        plant_fn = (
            'fn plant(cmd: &str) {\n'
            '    match cmd {\n'
            '        "invert_active_color" => {}\n'
            '        _ => {}\n'
            '    }\n'
            '}\n'
        )

        # Arm 9: after `#[cfg(test)]` on a `use`, a live site is counted once.
        try:
            plant_path.write_text(
                "#[cfg(test)]\nuse std::fmt;\n\n" + plant_fn,
                encoding="utf-8",
                newline="",
            )
            c_use = run_census(tmp, rel_files=[plant_rel])
            got_use = c_use.counts[(plant_rel, "invert_active_color")]
            check(
                got_use == 1,
                f"arm 9: site after #[cfg(test)] use counted once (found {got_use})",
            )
        finally:
            plant_path.unlink(missing_ok=True)

        # Arm 10: after `#[cfg(test)] mod tests;`, a live site is counted once.
        try:
            plant_path.write_text(
                "#[cfg(test)]\nmod tests;\n\n" + plant_fn,
                encoding="utf-8",
                newline="",
            )
            c_ext = run_census(tmp, rel_files=[plant_rel])
            got_ext = c_ext.counts[(plant_rel, "invert_active_color")]
            check(
                got_ext == 1,
                f"arm 10: site after #[cfg(test)] mod tests; counted once (found {got_ext})",
            )
        finally:
            plant_path.unlink(missing_ok=True)

        # Arm 11: after an inline test module holding the same site, counted once.
        try:
            plant_path.write_text(
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    fn inside(cmd: &str) {\n"
                "        if true {\n"
                "        }\n"
                "        match cmd {\n"
                '            "invert_active_color" => {}\n'
                "            _ => {}\n"
                "        }\n"
                "    }\n"
                "}\n\n"
                + plant_fn,
                encoding="utf-8",
                newline="",
            )
            c_after = run_census(tmp, rel_files=[plant_rel])
            got_after = c_after.counts[(plant_rel, "invert_active_color")]
            check(
                got_after == 1,
                f"arm 11: site after inline test module counted once (found {got_after})",
            )
        finally:
            plant_path.unlink(missing_ok=True)

        # Arm 12: a test module whose `}` sits at another indentation is named.
        try:
            plant_path.write_text(
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    fn helper() {\n"
                "    }\n"
                "  }\n",
                encoding="utf-8",
                newline="",
            )
            v_unclosed, _, _ = check_repo(tmp, rel_files=[*rel_files, plant_rel])
            prefix = f"unclosed test module: {plant_rel}:1 "
            check(
                any(msg.startswith(prefix) for msg in v_unclosed),
                f"arm 12: unclosed test module named `{prefix}...`: {v_unclosed}",
            )
        finally:
            plant_path.unlink(missing_ok=True)

        # Arm 13: commented-out Rust arm adds no site and no violation.
        try:
            swatches_path.write_text(
                swatches_orig.replace(
                    marker,
                    marker + '        // "invert_active_color" => {},\n',
                    1,
                ),
                encoding="utf-8",
                newline="",
            )
            v_cmt, c_cmt, _ = check_repo(tmp, rel_files=rel_files)
            check(
                v_cmt == [] and c_cmt.total_sites == c_clean.total_sites,
                f"arm 13: commented-out arm ignored (violations={v_cmt}, sites={c_cmt.total_sites}/{c_clean.total_sites})",
            )
        finally:
            swatches_path.write_text(swatches_orig, encoding="utf-8", newline="")

        # Arm 14: guarded Rust arm (`"..." if true =>`) is named as unlisted.
        try:
            swatches_path.write_text(
                swatches_orig.replace(
                    marker,
                    marker + '        "invert_active_color" if true => {},\n',
                    1,
                ),
                encoding="utf-8",
                newline="",
            )
            v_grd, _, _ = check_repo(tmp, rel_files=rel_files)
            check(
                any(
                    "unlisted" in msg
                    and swatches_rel in msg
                    and "invert_active_color" in msg
                    for msg in v_grd
                ),
                f"arm 14: guarded Rust arm named as unlisted: {v_grd}",
            )
        finally:
            swatches_path.write_text(swatches_orig, encoding="utf-8", newline="")

        # Arm 15: exempt action site leaves no violation and raises exempt count by 1.
        action_verbs = load_actions(tmp)
        _, rust_nr = load_not_run(tmp)
        exempt_act = sorted(
            act for act, verbs in action_verbs.items() if verbs & rust_nr
        )[0]
        try:
            swatches_path.write_text(
                swatches_orig.replace(
                    marker,
                    marker + f'        "{exempt_act}" => {{}},\n',
                    1,
                ),
                encoding="utf-8",
                newline="",
            )
            v_ex, c_ex, _ = check_repo(tmp, rel_files=rel_files)
            check(
                v_ex == []
                and c_ex.exempt_sites == c_clean.exempt_sites + 1
                and c_ex.total_sites == c_clean.total_sites,
                f"arm 15: exempt action `{exempt_act}` raises exempt count by 1 "
                f"(violations={v_ex}, exempt={c_ex.exempt_sites}/{c_clean.exempt_sites}, "
                f"total={c_ex.total_sites}/{c_clean.total_sites})",
            )
        finally:
            swatches_path.write_text(swatches_orig, encoding="utf-8", newline="")

        # Arm 16: invalid `sites` values (0, -1, True, "1") are each named.
        missed_bad: list[object] = []
        try:
            for bad_val in (0, -1, True, "1"):
                al_bad = json.loads(al_orig)
                al_bad["rows"][0]["sites"] = bad_val
                al_path.write_text(
                    json.dumps(al_bad, indent=1) + "\n",
                    encoding="utf-8",
                    newline="",
                )
                v_bad, _, _ = check_repo(tmp, rel_files=rel_files)
                needle = f"invalid sites {bad_val!r}"
                if not any(
                    needle in msg
                    and dropped["file"] in msg
                    and dropped["action"] in msg
                    for msg in v_bad
                ):
                    missed_bad.append(bad_val)
            check(
                not missed_bad,
                f"arm 16: invalid sites values named (missed={missed_bad})",
            )
        finally:
            al_path.write_text(al_orig, encoding="utf-8", newline="")

        # Arm 17: every source emptied and empty allowlist give exactly the two floor violations.
        with tempfile.TemporaryDirectory(prefix="native-dispatch-floor-") as td_floor:
            tmp_floor = Path(td_floor)
            for meta in (
                "workspace/actions.yaml",
                "test_fixtures/unknown_effect/shipped_verbs.json",
            ):
                src = tmp.joinpath(*meta.split("/"))
                dst = tmp_floor.joinpath(*meta.split("/"))
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(src.read_bytes())
            al_empty = tmp_floor / "scripts" / "native_dispatch_allowlist.json"
            al_empty.parent.mkdir(parents=True, exist_ok=True)
            al_empty.write_text('{"rows": []}\n', encoding="utf-8", newline="")
            for rel in rel_files:
                p = tmp_floor.joinpath(*rel.split("/"))
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("", encoding="utf-8", newline="")
            v_floor, _, _ = check_repo(tmp_floor, rel_files=rel_files)
            check(
                sorted(v_floor)
                == [
                    "floor: the allowlist has 0 rows",
                    "floor: the census found 0 sites",
                ],
                f"arm 17: empty sources + empty allowlist give exactly the two floor violations: {v_floor}",
            )

        # Arms 18-19: `main(["--root", <copy>])` end-to-end (clean and planted).
        subprocess.run(["git", "init", "-q"], cwd=tmp, check=True)
        subprocess.run(["git", "add", "-A"], cwd=tmp, check=True)

        # Arm 18: clean repo returns 0 and prints exact PASS + blind-spots lines.
        buf_pass = io.StringIO()
        with contextlib.redirect_stdout(buf_pass):
            rc_pass = main(["--root", td])
        expected_pass = (
            f"check_native_dispatch: PASS ({n_clean} rows, {c_clean.total_sites} sites "
            f"[{c_clean.named_sites} named, {c_clean.unknown_subject_sites} ?SUBJECT], "
            f"{c_clean.exempt_sites} exempt sites)\n"
            f"  {BLIND_SPOTS_NOTE}\n"
        )
        check(
            rc_pass == 0 and buf_pass.getvalue() == expected_pass,
            f"arm 18: main() clean pass (rc={rc_pass}, got={buf_pass.getvalue()!r})",
        )

        # Arm 19: planted swatches arm returns 1, line 1 starts FAIL, names the pair.
        try:
            swatches_path.write_text(
                swatches_orig.replace(
                    marker,
                    marker + '        "invert_active_color" => {},\n',
                    1,
                ),
                encoding="utf-8",
                newline="",
            )
            buf_fail = io.StringIO()
            with contextlib.redirect_stdout(buf_fail):
                rc_fail = main(["--root", td])
            fail_lines = buf_fail.getvalue().splitlines()
            check(
                rc_fail == 1
                and bool(fail_lines)
                and fail_lines[0].startswith("check_native_dispatch: FAIL (")
                and any(
                    swatches_rel in ln and "invert_active_color" in ln
                    for ln in fail_lines[1:]
                ),
                f"arm 19: main() planted failure (rc={rc_fail}, lines={fail_lines})",
            )
        finally:
            swatches_path.write_text(swatches_orig, encoding="utf-8", newline="")

    # Arms 20-21: `discover_files` on a temporary git repo with ASCII, non-ASCII, and /Tests/.
    with tempfile.TemporaryDirectory(prefix="native-dispatch-paths-") as td_paths:
        tmp_paths = Path(td_paths)
        ascii_rel = "jas_dioxus/src/ascii_plant.rs"
        non_ascii_rel = "jas_dioxus/src/\u00e9_plant.rs"
        tests_rel = "jas_dioxus/src/Tests/t.rs"
        for rel in (ascii_rel, non_ascii_rel, tests_rel):
            p = tmp_paths.joinpath(*rel.split("/"))
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("", encoding="utf-8", newline="")
        subprocess.run(["git", "init", "-q"], cwd=tmp_paths, check=True)
        subprocess.run(["git", "add", "-A"], cwd=tmp_paths, check=True)
        discovered = discover_files(tmp_paths)
        check(
            ascii_rel in discovered and non_ascii_rel in discovered,
            f"arm 20: discover_files lists both ASCII and non-ASCII paths: {discovered}",
        )
        check(
            tests_rel not in discovered,
            f"arm 21: discover_files excludes /Tests/ path: {discovered}",
        )

    for item in failures:
        print(f"  FAIL: {item}")
    print(
        f"check_native_dispatch --self-test: {len(ran)} arm(s), "
        f"{len(failures)} failure(s)"
    )
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument(
        "--self-test",
        action="store_true",
        help="Run self-test arms against a scratch copy of the repo",
    )
    ap.add_argument(
        "--root",
        type=Path,
        default=REPO_ROOT,
        help="Repository root to scan (default: this repository)",
    )
    args = ap.parse_args(argv)

    if args.self_test:
        return self_test()

    violations, census, row_count = check_repo(args.root)
    if violations:
        print(
            f"check_native_dispatch: FAIL ({len(violations)} violation(s); "
            f"{row_count} allowlist rows, {census.total_sites} sites "
            f"[{census.named_sites} named, {census.unknown_subject_sites} ?SUBJECT], "
            f"{census.exempt_sites} exempt sites)"
        )
        for msg in violations:
            print(f"  - {msg}")
        return 1

    print(
        f"check_native_dispatch: PASS ({row_count} rows, {census.total_sites} sites "
        f"[{census.named_sites} named, {census.unknown_subject_sites} ?SUBJECT], "
        f"{census.exempt_sites} exempt sites)"
    )
    print(f"  {BLIND_SPOTS_NOTE}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
