"""THE SET-LITERAL LAW, in the reference (STATUS-jas row 442).

In a ``set:`` effect a STRING value is an expression and is evaluated; any
other YAML value (bool, number, null, list, map) is stored as itself, and a
list or map is not walked for expressions (SET_EFFECT.md section 4). The
shared corpus under ``test_fixtures/set_literals`` holds the cases; the Rust
engine and Swift read it too.
"""

from __future__ import annotations

import copy
import json
import pathlib

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

ROOT = pathlib.Path(__file__).resolve().parents[2]
CORPUS_PATH = ROOT / "test_fixtures" / "set_literals" / "set_literals.json"


def _json_equal(a, b) -> bool:
    """Compare two JSON-decoded values, comparing numbers by numeric value
    while keeping booleans distinct from numbers."""
    if isinstance(a, bool) or isinstance(b, bool):
        return isinstance(a, bool) and isinstance(b, bool) and a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return float(a) == float(b)
    if type(a) is not type(b):
        return False
    if isinstance(a, list):
        return len(a) == len(b) and all(_json_equal(x, y) for x, y in zip(a, b))
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(_json_equal(a[k], b[k]) for k in a)
    return a == b


def _canonical_json(value) -> str:
    return json.dumps(value, sort_keys=True)


def test_set_stores_a_non_string_literal_as_itself():
    corpus = json.loads(CORPUS_PATH.read_text(encoding="utf-8"))
    cases = corpus.get("cases")
    assert isinstance(cases, list) and len(cases) > 0, "set_literals corpus has no cases"

    seen: set[str] = set()
    failures: list[str] = []

    for case in cases:
        name = case.get("name")
        assert isinstance(name, str) and name, f"case missing name: {case!r}"
        assert name not in seen, f"duplicate case {name!r}"
        seen.add(name)

        setup = case.get("setup")
        set_map = case.get("set")
        expected = case.get("expected")
        assert isinstance(setup, dict), f"{name}: setup must be an object"
        assert isinstance(set_map, dict), f"{name}: set must be an object"
        assert isinstance(expected, dict) and len(expected) > 0, (
            f"{name}: expected must read at least one key"
        )

        store = StateStore()
        for k, v in setup.items():
            store.set(k, copy.deepcopy(v))

        run_effects([{"set": copy.deepcopy(set_map)}], {}, store)

        for key in sorted(expected):
            want = expected[key]
            got_raw = store.get(key)
            got_text = _canonical_json(got_raw)
            got_val = json.loads(got_text)
            if not _json_equal(got_val, want):
                failures.append(
                    f"{name}: {key} is {got_text}, the corpus pins {_canonical_json(want)}"
                )

    assert not failures, "set-literal law failures:\n" + "\n".join(failures)
