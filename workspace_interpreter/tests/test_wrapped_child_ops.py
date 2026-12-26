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


def _o424_drawn_stroke_and_ctm(doc, target_id: str) -> tuple[float, object]:
    import math
    from geometry.element import Group, Layer, Transform, TransformedElem

    hits = []

    def walk(el, anc):
        if getattr(el, "id", None) == target_id:
            hits.append((el, anc))
        nxt = list(anc)
        tf = getattr(el, "transform", None)
        if tf is not None:
            nxt.append((tf, True))
        if isinstance(el, TransformedElem):
            nxt.append((el.matrix, el.scale_strokes))
            walk(el.child, nxt)
        elif isinstance(el, (Group, Layer)):
            for c in el.children:
                walk(c, nxt)

    for lay in doc.layers:
        walk(lay, [])
    assert len(hits) == 1, f"{target_id}: found {len(hits)}"
    el, anc = hits[0]
    own = getattr(el, "transform", None)
    steps = list(anc) + ([(own, True)] if own is not None else [])
    ctm = Transform()
    s_scale = 1.0
    for t, sc in steps:
        ctm = ctm.multiply(t)
        if sc:
            s = max(abs(t.a), abs(t.b), abs(t.c), abs(t.d))
            if s == 0.0:
                s_scale = 0.0
            else:
                a, b, c, d = t.a / s, t.b / s, t.c / s, t.d / s
                s_scale *= s * math.sqrt(abs(a * d - b * c))
    sw = el.stroke.width * s_scale if getattr(el, "stroke", None) else 0.0
    return sw, ctm


def _o424_ctm_close(a, b, rel: float = 1e-5) -> bool:
    return all(
        abs(x - y) <= rel * max(1.0, abs(x), abs(y))
        for x, y in zip((a.a, a.b, a.c, a.d, a.e, a.f), (b.a, b.b, b.c, b.d, b.e, b.f))
    )


def test_o424_four_acts_preserve_scale_strokes_off_and_mask_focus():
    """Order 424: the four acts preserve Scale Strokes OFF across extraction,
    keep mask focus/isolation alive across RewrapGroup + undo, and handle
    OFF-in-ON, ON-in-OFF, L1 (k==0), L2 (small-scale), L3 (huge-scale), and
    M1 (duplicate-id <use>)."""
    from document.controller import Controller
    from document.document import Document, ElementSelection
    from document.model import EditingTarget, Model
    from document.op_apply import op_apply
    from geometry.element import (
        Group, Layer, Mask, Rect, ReferenceElem, RgbColor, Stroke, Transform, TransformedElem,
    )

    black = RgbColor(0.0, 0.0, 0.0, 1.0)

    def mk_rect(eid: str, x: float, mask=None):
        return Rect(x=x, y=10.0, width=20.0, height=20.0, stroke=Stroke(color=black, width=2.0), id=eid, mask=mask)

    def mk_mask():
        return Mask(subtree=Group(children=(Rect(x=0.0, y=0.0, width=10.0, height=10.0),)),
                    clip=True, invert=False, disabled=False, linked=True)

    # 1. All 4 acts on scale2 OFF > Group + M2 mask focus + undo
    for act in ("group_selection", "wrap_in_layer", "unpack_group_at", "ungroup_selection"):
        w = TransformedElem(
            child=Group(children=(mk_rect("a", 0.0), mk_rect("b", 30.0, mask=mk_mask()))),
            matrix=Transform.scale(2.0, 2.0),
            scale_strokes=False,
        )
        doc = Document(layers=(Layer(name="L1", children=(w, mk_rect("after", 80.0))),))
        m = Model(doc)
        orig_focus = (0, 0, 0, 1)
        m.editing_target = EditingTarget(mask_path=orig_focus)
        m.mask_isolation_path = orig_focus
        m.begin_txn()
        if act == "group_selection":
            Controller(m).set_selection([ElementSelection.all(orig_focus), ElementSelection.all((0, 1))])
            Controller(m).group_selection()
        elif act == "wrap_in_layer":
            op_apply(m, {"op": "wrap_in_layer", "paths": [list(orig_focus)], "name": "L2"})
        elif act == "unpack_group_at":
            op_apply(m, {"op": "unpack_group_at", "path": [0, 0, 0]})
        else:
            Controller(m).set_selection([ElementSelection.all((0, 0, 0))])
            Controller(m).ungroup_selection()
        m.commit_txn()

        sw_b, ctm_b = _o424_drawn_stroke_and_ctm(m.document, "b")
        assert abs(sw_b - 2.0) <= 1e-6, f"{act}: drawn stroke {sw_b} != 2.0"
        assert _o424_ctm_close(ctm_b, Transform.scale(2.0, 2.0)), f"{act}: ctm {ctm_b}"
        assert m.editing_target.mask_path is not None, f"{act}: mask_path lost"
        assert m.mask_isolation_path == m.editing_target.mask_path, f"{act}: mask_isolation_path mismatch"
        focused = m.document.get_element_opt(m.editing_target.mask_path)
        assert focused is not None and focused.id == "b" and focused.mask is not None
        m.undo()
        assert m.editing_target.mask_path == orig_focus
        assert m.mask_isolation_path == orig_focus

    # 2. Nested OFF-in-ON, ON-in-OFF, L1 (k==0), L2 (small scale), L3 (huge scale)
    nested_cases = [
        ("off_in_on", Transform.scale(3.0, 3.0), True, Transform.scale(2.0, 2.0), False),
        ("on_in_off", Transform.scale(2.0, 2.0), False, Transform.scale(3.0, 3.0), True),
        ("l1_rank1_on_in_off", Transform.scale(2.0, 2.0), False, Transform.scale(2.0, 0.0), True),
        ("l2_small_on_in_off", Transform.scale(2.0, 2.0), False, Transform.scale(1e-5, 1e-5), True),
        ("l3_huge_on_in_off", Transform.scale(2.0, 2.0), False, Transform.scale(1e200, 1e200), True),
    ]
    for label, om, oon, im, ion in nested_cases:
        grp = Group(children=(mk_rect("r1", 10.0), mk_rect("r2", 40.0)))
        outer = TransformedElem(
            child=TransformedElem(child=grp, matrix=im, scale_strokes=ion),
            matrix=om,
            scale_strokes=oon,
        )
        doc = Document(layers=(Layer(name="L1", children=(outer,)),))
        sw0, ctm0 = _o424_drawn_stroke_and_ctm(doc, "r1")
        m = Model(doc)
        m.begin_txn()
        op_apply(m, {"op": "unpack_group_at", "path": [0, 0, 0, 0]})
        m.commit_txn()
        sw1, ctm1 = _o424_drawn_stroke_and_ctm(m.document, "r1")
        assert abs(sw1 - sw0) <= 1e-5 * max(1.0, abs(sw0)), f"{label}: stroke {sw1} != {sw0}"
        assert _o424_ctm_close(ctm1, ctm0), f"{label}: ctm {ctm1} != {ctm0}"

    # 3. M1: Duplicate-ID <use> (non-OFF, OFF with k=2, and pure OFF with k=1)
    turn = Transform.rotate(30.0)
    for mode, want_u in [
        ("non_off", Transform.scale(0.5, 0.5)),
        ("off_k2", Transform.scale(0.5, 0.5)),
        ("off_k1", Transform()),
    ]:
        g_inner = Group(children=(mk_rect("dup", 5.0),), transform=turn)
        lay_mid = Layer(name="Mid", children=(g_inner,), id="dup")
        g_outer = Group(
            children=(lay_mid,),
            transform=None if mode == "off_k1" else Transform.scale(2.0, 2.0),
        )
        top_child = (
            g_outer
            if mode == "non_off"
            else TransformedElem(child=g_outer, matrix=Transform.scale(3.0, 3.0), scale_strokes=False)
        )
        g_outer_p = (0, 0) if mode == "non_off" else (0, 0, 0)
        g_inner_p = (0, 0, 0, 0) if mode == "non_off" else (0, 0, 0, 0, 0)
        doc = Document(
            layers=(Layer(name="L1", children=(top_child, ReferenceElem(target="dup", id="u1"))),),
            selection=frozenset({ElementSelection.all(g_outer_p), ElementSelection.all(g_inner_p)}),
        )
        m = Model(doc)
        m.begin_txn()
        Controller(m).ungroup_selection()
        m.commit_txn()
        u1 = m.document.layers[0].children[-1]
        assert u1.id == "u1"
        got_u = u1.transform or Transform()
        assert _o424_ctm_close(got_u, want_u), f"M1 {mode}: u1.transform={got_u}, want={want_u}"
