"""Shared Scale parity corpus (``test_fixtures/algorithms/scale_wrap.json``)
against the Python reference implementation.

Covers ``drag_to_scale_factors`` and ``wrap_scale_over_paths``.

Rust reads the same file in
``jas_dioxus/src/interpreter/effects.rs::scale_drag_corpus_matches_in_every_vector``
and ``jas_dioxus/src/document/op_apply.rs::scale_wrap_corpus_matches_in_every_vector``;
Swift in ``JasSwift/Tests/Document/ScaleWrapCorpusTests.swift``
(``scaleDragCorpusMatchesInEveryVector`` and ``scaleWrapCorpusMatchesInEveryVector``).
"""

from __future__ import annotations

import json
import math
import os

from workspace_interpreter.state_store import _op_layer_on_path
from workspace_interpreter.transform_law import drag_to_scale_factors

_op_layer_on_path()

from document.op_apply import wrap_scale_over_paths
from geometry.element import Transform
from geometry.test_json import document_to_test_json, test_json_to_document

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "algorithms", "scale_wrap.json")

EXPECTED_FUNCTIONS = {"drag_to_scale_factors", "wrap_scale_over_paths"}


def _load_vectors() -> list[dict]:
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    vectors = data.get("vectors")
    assert isinstance(vectors, list), "scale_wrap.json must carry a 'vectors' list"
    return vectors


def test_scale_wrap_corpus_shape():
    vectors = _load_vectors()
    assert len(vectors) >= 22, f"expected at least 22 vectors, got {len(vectors)}"
    seen: set[str] = set()
    functions: set[str] = set()
    for i, vec in enumerate(vectors):
        name = vec.get("name")
        assert isinstance(name, str) and name, f"vector[{i}] missing non-empty name"
        assert name not in seen, f"duplicate vector name: {name!r}"
        seen.add(name)
        fn = vec.get("function")
        assert fn in EXPECTED_FUNCTIONS, (
            f"{name}: unexpected function {fn!r} (expected one of {sorted(EXPECTED_FUNCTIONS)})"
        )
        functions.add(fn)
    assert functions == EXPECTED_FUNCTIONS, (
        f"expected exactly functions {sorted(EXPECTED_FUNCTIONS)}, got {sorted(functions)}"
    )


def test_scale_drag_corpus_matches_in_every_vector():
    vectors = [v for v in _load_vectors() if v.get("function") == "drag_to_scale_factors"]
    assert len(vectors) >= 9, f"expected at least 9 drag_to_scale_factors vectors, got {len(vectors)}"
    failures: list[str] = []
    for vec in vectors:
        name = vec["name"]
        px, py, cx, cy, rx, ry, shift = vec["args"]
        exp_sx, exp_sy = vec["expected"]
        got_sx, got_sy = drag_to_scale_factors(px, py, cx, cy, rx, ry, shift)
        if (
            got_sx != exp_sx
            or got_sy != exp_sy
            or math.copysign(1.0, got_sx) != math.copysign(1.0, exp_sx)
            or math.copysign(1.0, got_sy) != math.copysign(1.0, exp_sy)
        ):
            failures.append(
                f"{name}: got ({got_sx!r}, {got_sy!r}) "
                f"[signs ({math.copysign(1.0, got_sx):+.0f}, {math.copysign(1.0, got_sy):+.0f})], "
                f"expected ({exp_sx!r}, {exp_sy!r}) "
                f"[signs ({math.copysign(1.0, exp_sx):+.0f}, {math.copysign(1.0, exp_sy):+.0f})]"
            )
    assert not failures, (
        f"{len(failures)} of {len(vectors)} drag_to_scale_factors vectors differ:\n"
        + "\n".join(failures)
    )


def test_scale_wrap_corpus_matches_in_every_vector():
    vectors = [v for v in _load_vectors() if v.get("function") == "wrap_scale_over_paths"]
    assert len(vectors) >= 13, f"expected at least 13 wrap_scale_over_paths vectors, got {len(vectors)}"
    failures: list[str] = []
    for vec in vectors:
        name = vec["name"]
        doc = test_json_to_document(json.dumps(vec["document"]))
        paths = [tuple(p) for p in vec["paths"]]
        m = vec["matrix"]
        matrix = Transform(a=m["a"], b=m["b"], c=m["c"], d=m["d"], e=m["e"], f=m["f"])
        corners = tuple(vec["corners"]) if vec["corners"] is not None else None
        out = wrap_scale_over_paths(doc, paths, matrix, vec["scale_strokes"], corners)
        got = json.loads(document_to_test_json(out))
        expected = vec["expected"]
        if got != expected:
            failures.append(
                f"{name}: wrapped document differs:\n"
                f"  got:      {json.dumps(got, sort_keys=True, separators=(',', ':'))}\n"
                f"  expected: {json.dumps(expected, sort_keys=True, separators=(',', ':'))}"
            )
    assert not failures, (
        f"{len(failures)} of {len(vectors)} wrap_scale_over_paths vectors differ:\n"
        + "\n".join(failures)
    )
