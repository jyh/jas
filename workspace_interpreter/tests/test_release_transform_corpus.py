"""Shared Release Transform corpus (``test_fixtures/algorithms/release_transform.json``)
against the Python reference implementation.

Rust reads the same file in
``jas_dioxus/src/geometry/test_json.rs::release_transform_corpus_matches_in_every_vector``
and Swift in
``JasSwift/Tests/Geometry/ReleaseTransformCorpusTests.swift::releaseTransformCorpusMatchesInEveryVector``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.element import TransformedElem
from geometry.test_json import _element_json, parse_element_json

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "algorithms", "release_transform.json")


def _load_vectors() -> list[dict]:
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    vectors = data.get("vectors")
    assert isinstance(vectors, list), "release_transform.json must carry a 'vectors' list"
    return vectors


def test_release_transform_corpus_shape():
    vectors = _load_vectors()
    assert len(vectors) >= 22, f"expected at least 22 vectors, got {len(vectors)}"
    seen: set[str] = set()
    for i, vec in enumerate(vectors):
        name = vec.get("name")
        assert isinstance(name, str) and name, f"vector[{i}] missing non-empty name"
        assert name not in seen, f"duplicate vector name: {name!r}"
        seen.add(name)
        assert vec.get("function") == "release_transform", (
            f"{name}: expected function 'release_transform', got {vec.get('function')!r}"
        )


def test_release_transform_corpus_matches_in_every_vector():
    vectors = _load_vectors()
    assert len(vectors) >= 22, f"expected at least 22 vectors, got {len(vectors)}"
    failures: list[str] = []
    for vec in vectors:
        name = vec["name"]
        elem = parse_element_json(vec["element"])
        if not isinstance(elem, TransformedElem):
            failures.append(f"{name}: element parsed to {type(elem).__name__}, expected TransformedElem")
            continue
        got = json.loads(_element_json(elem.released()))
        expected = vec["expected"]
        if got != expected:
            failures.append(
                f"{name}: released element differs:\n"
                f"  got:      {json.dumps(got, sort_keys=True, separators=(',', ':'))}\n"
                f"  expected: {json.dumps(expected, sort_keys=True, separators=(',', ':'))}"
            )
    assert not failures, (
        f"{len(failures)} of {len(vectors)} release_transform vectors differ:\n"
        + "\n".join(failures)
    )
