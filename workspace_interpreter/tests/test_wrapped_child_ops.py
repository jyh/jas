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
from document.model import EditingTarget, Model
from document.op_apply import op_apply
from geometry.element import Group, Layer, Mask, Rect, Transform, TransformedElem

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


def test_wrapped_group_unpack_focus_and_selection_remap():
    """Order 345(f): unpack_group_at and ungroup_selection on a wrapped group
    remap open mask focus, mask isolation, and child selection cleanly forward
    and back on Undo."""
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)
    for tc in data["focus_cases"]:
        name = tc["name"]
        m_a = Mask(subtree=Group(children=(Rect(x=0.0, y=0.0, width=5.0, height=5.0, id="ma"),)))
        m_g = Mask(subtree=Group(children=(Rect(x=0.0, y=0.0, width=5.0, height=5.0, id="mg"),)))
        m_after = Mask(subtree=Group(children=(Rect(x=0.0, y=0.0, width=5.0, height=5.0, id="maf"),)))
        a = Rect(x=10.0, y=0.0, width=10.0, height=10.0, id="a", mask=m_a)
        b = Rect(x=30.0, y=0.0, width=10.0, height=10.0, id="b")
        g = Group(children=(a, b), id="g", mask=m_g)
        w = TransformedElem(
            child=g,
            matrix=Transform(2.0, 0.0, 0.0, 2.0, 0.0, 0.0),
            scale_strokes=True,
            id="w",
        )
        before = Rect(x=500.0, y=0.0, width=10.0, height=10.0, id="before")
        after = Rect(x=900.0, y=0.0, width=10.0, height=10.0, id="after", mask=m_after)
        doc = Document(
            layers=(Layer(children=(before, w, after), name="L"),),
            selection=Selection(ElementSelection.all(tuple(p)) for p in tc["initial_selection"]),
        )
        model = Model(document=doc)
        init_focus = tuple(tc["initial_mask_focus"])
        model.editing_target = EditingTarget.mask(init_focus)
        model.mask_isolation_path = init_focus

        model.begin_txn()
        op_apply(model, tc["op"])
        model.commit_txn()

        got_sel = sorted(list(es.path) for es in model.document.selection)
        want_sel = sorted(tc["expect_selection"])
        assert got_sel == want_sel, f"{name}: selection {got_sel} != {want_sel}"

        want_focus = tuple(tc["expect_mask_focus"]) if tc["expect_mask_focus"] is not None else None
        assert model.editing_target.mask_path == want_focus, (
            f"{name}: editing_target {model.editing_target.mask_path} != {want_focus}"
        )
        assert model.mask_isolation_path == want_focus, (
            f"{name}: mask_isolation_path {model.mask_isolation_path} != {want_focus}"
        )

        assert model.can_undo, f"{name}: expected undoable"
        model.undo()
        got_undo_sel = sorted(list(es.path) for es in model.document.selection)
        want_undo_sel = sorted(tc["expect_undo_selection"])
        assert got_undo_sel == want_undo_sel, f"{name}: undo sel {got_undo_sel} != {want_undo_sel}"
        want_undo_focus = (
            tuple(tc["expect_undo_mask_focus"]) if tc["expect_undo_mask_focus"] is not None else None
        )
        assert model.editing_target.mask_path == want_undo_focus, (
            f"{name}: undo editing_target {model.editing_target.mask_path} != {want_undo_focus}"
        )
        assert model.mask_isolation_path == want_undo_focus, (
            f"{name}: undo mask_isolation_path {model.mask_isolation_path} != {want_undo_focus}"
        )

        if want_focus is not None:
            model.redo()
            assert model.editing_target.mask_path == want_focus, f"{name}: redo editing_target"
            assert model.mask_isolation_path == want_focus, f"{name}: redo mask_isolation_path"
