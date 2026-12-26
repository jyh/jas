"""Shared parity corpus (``test_fixtures/algorithms/copy_selection_transform_and_together.json``)
for Item 300:
(a) ``copy_selection`` converts document-space deltas via ``_document_delta_to_local``;
(b) ``together`` (``moves_on_page``) unwraps ``TransformedElem`` wrappers around scaled live copies.

Twin runners:
- Rust: ``jas_dioxus/src/document/together.rs::copy_selection_transform_and_together_corpus``
- Swift: ``JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::copySelectionTransformAndTogetherCorpus``
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
JAS_DIR = os.path.join(REPO_ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from document.controller import _accumulated_transform
from document.document import ElementSelection, Selection
from document.model import Model
from document.op_apply import op_apply
from geometry.element import aabb_through
from geometry.live import resolver_from_document
from geometry.svg import svg_to_document
import workspace_interpreter.effects as effects

CORPUS_PATH = os.path.join(
    REPO_ROOT, "test_fixtures", "algorithms", "copy_selection_transform_and_together.json"
)


def _box_on_page(doc, path: tuple[int, ...]) -> tuple[float, float, float, float]:
    elem = doc.get_element(path)
    res = resolver_from_document(doc)
    local = effects._resolved_bounds_with(elem, doc, [res], "geometric_bounds")
    assert local is not None, f"empty bounds at {path}"
    tf = _accumulated_transform(doc, path, include_own=True)
    return aabb_through(local, tf) if tf is not None else local


def test_copy_selection_transform_and_together_corpus():
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)

    for case in data["copy_cases"]:
        name = case["name"]
        sel_path = tuple(case["select_path"])
        dx, dy = float(case["dx"]), float(case["dy"])
        doc = svg_to_document(case["svg"])
        before = _box_on_page(doc, sel_path)

        m = Model()
        m.set_document_unbracketed(
            dataclasses.replace(doc, selection=Selection([ElementSelection.all(sel_path)]))
        )
        m.begin_txn()
        op_apply(m, {"op": "copy_selection", "dx": dx, "dy": dy})
        m.commit_txn()

        copy_path = sel_path[:-1] + (sel_path[-1] + 1,)
        after = _box_on_page(m.document, copy_path)
        got_dx = after[0] - before[0]
        got_dy = after[1] - before[1]
        assert abs(got_dx - dx) < 1e-3 and abs(got_dy - dy) < 1e-3, (
            f"{name}: copy shifted by ({got_dx:.3f}, {got_dy:.3f}), expected ({dx}, {dy})"
        )

    for case in data["together_cases"]:
        name = case["name"]
        doc = svg_to_document(case["svg"])
        m = Model()
        m.set_document_unbracketed(doc)
        for op in case["setup_ops"]:
            m.begin_txn()
            op_apply(m, op)
            m.commit_txn()

        measure = tuple(case["measure_path"])
        before = _box_on_page(m.document, measure)
        sel = Selection([ElementSelection.all(tuple(p)) for p in case["move_paths"]])
        m.set_document_unbracketed(dataclasses.replace(m.document, selection=sel))
        dx, dy = float(case["dx"]), float(case["dy"])
        m.begin_txn()
        op_apply(m, {"op": "move_selection", "dx": dx, "dy": dy})
        m.commit_txn()

        after = _box_on_page(m.document, measure)
        got_dx = after[0] - before[0]
        got_dy = after[1] - before[1]
        assert abs(got_dx - dx) < 1e-3 and abs(got_dy - dy) < 1e-3, (
            f"{name}: moved by ({got_dx:.3f}, {got_dy:.3f}), expected ({dx}, {dy})"
        )
