"""Shared parity corpus (``test_fixtures/algorithms/wrap_nested_paths.json``)
for Item 268: ``wrap_in_group`` and ``wrap_in_layer`` drop descendant and
duplicate paths when an ancestor is already listed (matching ``move_elements``).

Twin runners:
- Rust: ``jas_dioxus/src/document/op_apply.rs::wrap_nested_paths_corpus``
- Swift: ``JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::wrapNestedPathsCorpus``
"""

from __future__ import annotations

import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS = os.path.join(_ROOT, "jas")
if _JAS not in sys.path:
    sys.path.insert(0, _JAS)

from document.model import Model
from document.op_apply import op_apply
from geometry.svg import svg_to_document

_FIXTURE = os.path.join(
    _ROOT, "test_fixtures", "algorithms", "wrap_nested_paths.json"
)


def _all_ids(doc) -> list[str]:
    out: list[str] = []

    def walk(e):
        eid = getattr(e, "id", None)
        if eid is not None:
            out.append(eid)
        for c in getattr(e, "children", None) or ():
            walk(c)

    for layer in doc.layers:
        walk(layer)
    return out


def test_wrap_nested_paths_corpus():
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)

    for case in data["cases"]:
        name = case["name"]
        doc = svg_to_document(data["svg"])
        m = Model(document=doc)
        m.begin_txn()
        op_apply(m, case["op"])
        m.commit_txn()

        assert len(m.document.layers) == case["expect_layer_count"], f"{name}: layers"
        container = m.document.get_element(tuple(case["expect_new_container_path"]))
        got_child_ids = [getattr(c, "id", None) for c in container.children]
        assert got_child_ids == case["expect_child_ids"], (
            f"{name}: child ids {got_child_ids!r} != {case['expect_child_ids']!r}"
        )
        ids = _all_ids(m.document)
        assert ids.count("p") == case["expect_total_p_count"], f"{name}: p count in {ids!r}"
        assert len(ids) == len(set(ids)), f"{name}: duplicate ids {ids!r}"
