"""Shared Detach corpus (``test_fixtures/algorithms/detach.json``)
against the Python reference implementation.

Rust reads the same file in
``jas_dioxus/src/geometry/test_json.rs::detach_corpus_matches_in_every_vector``
and Swift in
``JasSwift/Tests/Geometry/DetachCorpusTests.swift::detachCorpusMatchesInEveryVector``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.element import ReferenceElem
from geometry.live import DictResolver
from geometry.test_json import _element_json, parse_element_json

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "algorithms", "detach.json")


def _load_vectors() -> list[dict]:
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    vectors = data.get("vectors")
    assert isinstance(vectors, list), "detach.json must carry a 'vectors' list"
    return vectors


def test_detach_corpus_shape():
    vectors = _load_vectors()
    assert len(vectors) >= 26, f"expected at least 26 vectors, got {len(vectors)}"
    seen: set[str] = set()
    for i, vec in enumerate(vectors):
        name = vec.get("name")
        assert isinstance(name, str) and name, f"vector[{i}] missing non-empty name"
        assert name not in seen, f"duplicate vector name: {name!r}"
        seen.add(name)
        assert vec.get("function") == "detach", (
            f"{name}: expected function 'detach', got {vec.get('function')!r}"
        )


def test_detach_corpus_matches_in_every_vector():
    vectors = _load_vectors()
    assert len(vectors) >= 26, f"expected at least 26 vectors, got {len(vectors)}"
    failures: list[str] = []
    for vec in vectors:
        name = vec["name"]
        targets = {
            k: parse_element_json(v)
            for k, v in (vec.get("targets") or {}).items()
        }
        elem = parse_element_json(vec["element"])
        if not isinstance(elem, ReferenceElem):
            failures.append(f"{name}: element parsed to {type(elem).__name__}, expected ReferenceElem")
            continue
        detached = elem.detached(DictResolver(targets))
        got = None if detached is None else json.loads(_element_json(detached))
        expected = vec["expected"]
        if got != expected:
            failures.append(
                f"{name}: detached element differs:\n"
                f"  got:      {json.dumps(got, sort_keys=True, separators=(',', ':'))}\n"
                f"  expected: {json.dumps(expected, sort_keys=True, separators=(',', ':'))}"
            )
    assert not failures, (
        f"{len(failures)} of {len(vectors)} detach vectors differ:\n"
        + "\n".join(failures)
    )
