"""Shared parity test for Row 903 (`test_fixtures/algorithms/wrapped_child_ops.json`):
operations on what a TransformedElem scale wrapper holds preserve on-page
geometry, keep selection valid, and undo cleanly.

Twin runners:
- Rust: `jas_dioxus/src/document/op_apply.rs::wrapped_child_ops_corpus`
- Swift: `JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::wrappedChildOpsCorpus`
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS = os.path.join(_ROOT, "jas")
if _JAS not in sys.path:
    sys.path.insert(0, _JAS)

from document.document import Document, ElementSelection, Selection
from document.model import Model
from document.op_apply import op_apply
from geometry.element import Group, Layer, Rect, Transform, TransformedElem

_FIXTURE = os.path.join(_ROOT, "test_fixtures", "algorithms", "wrapped_child_ops.json")


def _leaves(doc: Document) -> list[tuple[str | None, float, float]]:
    out: list[tuple[str | None, float, float]] = []

    def walk(e, m: Transform):
        t = getattr(e, "transform", None)
        if t is not None:
            m = m.multiply(t)
        if isinstance(e, TransformedElem):
            walk(e.child, m.multiply(e.matrix))
            return
        if isinstance(e, Group):
            for c in e.children:
                walk(c, m)
            return
        out.append((e.id, round(m.a * e.x + m.c * e.y + m.e, 3), round(m.a * e.width, 3)))

    for layer in doc.layers:
        walk(layer, Transform())
    return out


def _make_doc(subject: str, sel: list[list[int]]) -> Document:
    r = lambda x, eid: Rect(x=x, y=0.0, width=10.0, height=10.0, id=eid)
    child = r(10.0, "in") if subject == "rect" else Group(children=(r(10.0, "a"), r(30.0, "b")))
    w = TransformedElem(child=child, matrix=Transform(2.0, 0.0, 0.0, 2.0, 0.0, 0.0), scale_strokes=True)
    layer = Layer(children=(r(500.0, "before"), w, r(900.0, "after")), name="L")
    return dataclasses.replace(
        Document(layers=(layer,)),
        selection=Selection(ElementSelection.all(tuple(p)) for p in sel),
    )


def test_wrapped_child_ops_corpus():
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)
    for tc in data["cases"]:
        name = tc["name"]
        doc = _make_doc(tc["subject"], tc["initial_selection"])
        before_leaves = _leaves(doc)
        before_sel = sorted(list(es.path) for es in doc.selection)
        model = Model(document=doc)
        model.begin_txn()
        op_apply(model, tc["op"])
        model.commit_txn()

        got_leaves = _leaves(model.document)
        want_leaves = [(x[0], float(x[1]), float(x[2])) for x in tc["expect_leaves"]]
        assert got_leaves == want_leaves, f"{name}: leaves {got_leaves} != {want_leaves}"

        got_sel = sorted(list(es.path) for es in model.document.selection)
        want_sel = sorted(tc["expect_selection"])
        assert got_sel == want_sel, f"{name}: selection {got_sel} != {want_sel}"
        for p in got_sel:
            assert model.document.get_element_opt(tuple(p)) is not None, f"{name}: dangling selection {p}"

        if model.can_undo:
            model.undo()
            assert _leaves(model.document) == before_leaves, f"{name}: undo leaves mismatch"
            assert sorted(list(es.path) for es in model.document.selection) == before_sel, f"{name}: undo sel mismatch"
