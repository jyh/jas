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
2. FILES: `git ls-files JasSwift/Sources JasSwift/App jas_dioxus/src` ending
   `.swift` or `.rs`, excluding any path containing `/Tests/`. In a Rust file,
   every line from the first line matching `^\\s*#\\[cfg\\(test\\)\\]` on is skipped.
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
* Whether a `Y` site genuinely runs the YAML (a class is a reader's word,
  checked by nobody).

Usage:
    python scripts/check_native_dispatch.py              # run the gate
    python scripts/check_native_dispatch.py --self-test  # run self-test arms
    python scripts/check_native_dispatch.py --root DIR   # scan an alternate tree
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from collections import Counter
from dataclasses import dataclass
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
    "an action name built at run time, and whether a Y site really runs "
    "the YAML (a class is a reader's word, checked by nobody)"
)


@dataclass
class CensusResult:
    counts: Counter[tuple[str, str]]
    named_sites: int
    unknown_subject_sites: int
    exempt_sites: int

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
        ["git", "ls-files", "JasSwift/Sources", "JasSwift/App", "jas_dioxus/src"],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    files = [
        p for p in proc.stdout.splitlines()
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

    for rel_path in files:
        is_swift = rel_path.endswith(".swift")
        full_path = root.joinpath(*rel_path.split("/"))
        raw_lines = full_path.read_text(encoding="utf-8").splitlines()

        code_lines: list[str] = []
        for line in raw_lines:
            if not is_swift and CFG_TEST_RE.match(line):
                break
            code_lines.append(line.split("//", 1)[0])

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


def self_test() -> int:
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
