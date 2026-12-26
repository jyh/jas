"""Where a row of the Layers panel lands when it is let go over another
(layers.yaml, Drag-and-Drop; the reference's arm).

Replays ``test_fixtures/algorithms/layers_drop_landing.json``: the landing, and
the drawing once ``move_elements`` has run with it. Twins: Rust
``document/layers_drop.rs``, Swift ``Tests/Panels/LayersDropTests.swift``.
"""

from __future__ import annotations

import json
import os
import sys

import pytest

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS_DIR = os.path.join(_ROOT, "jas")
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

from document.model import Model
from document.op_apply import drop_landing, op_apply
from geometry.element import Group, Layer
from geometry.svg import svg_to_document

_FIXTURES = os.path.join(_ROOT, "test_fixtures")

with open(os.path.join(_FIXTURES, "algorithms", "layers_drop_landing.json"), encoding="utf-8") as _f:
    _CORPUS = json.load(_f)

with open(os.path.join(_FIXTURES, "algorithms", "layers_drop_panel_state.json"), encoding="utf-8") as _f:
    _PANEL_STATE_CORPUS = json.load(_f)


def _outline(elements) -> str:
    """The drawing in one line, bottom first: a layer by its name, any other
    element by its id, and what a layer or a group holds in brackets. A scaled
    group is told as one element."""
    def one(e):
        if not isinstance(e, Group):
            return e.id or e.child.id
        return f"{e.name if isinstance(e, Layer) else e.id}({_outline(e.children)})"
    return " ".join(one(e) for e in elements)


def _apply(model, op):
    model.begin_txn()
    op_apply(model, op)
    model.commit_txn()


@pytest.mark.parametrize("case", _CORPUS["cases"], ids=lambda c: c["name"])
def test_layers_drop_landing(case):
    with open(os.path.join(_FIXTURES, "svg", _CORPUS["setup_svg"]), encoding="utf-8") as f:
        model = Model(svg_to_document(f.read()))
    for op in case.get("ops", []):
        _apply(model, op)
    before = _outline(model.document.layers)
    dragged = [tuple(p) for p in case["dragged"]]
    got = drop_landing(model.document, dragged, tuple(case["row"]), case["at"],
                       case.get("filtering", False))
    want = case["want"]
    if want is None:
        assert got is None
        return
    assert {"zone": got.zone, "parent": list(got.parent), "index": got.index, "refused": got.refused} == want
    if want["refused"] == "filter_active":
        return  # the panel's own rule: the operation knows no search
    _apply(model, {"op": "move_elements", "paths": case["dragged"], "parent": want["parent"], "index": want["index"]})
    assert _outline(model.document.layers) == case.get("after", before)


def test_the_corpus_asks_every_zone_and_every_rule():
    wants = [c["want"] for c in _CORPUS["cases"] if c["want"]]
    assert {w["zone"] for w in wants} == {"before", "into", "after"}
    assert {w["refused"] for w in wants} == {
        None, "into_itself_or_descendant", "locked_parent", "wrong_parent_kind", "filter_active"}


def _seed_layers_panel_state(model: Model, state: dict) -> None:
    model.layers_collapsed = {tuple(p) for p in state["collapsed"]}
    model.layers_isolation_stack = [tuple(p) for p in state["isolation_stack"]]
    model.layers_renaming = tuple(state["renaming"]) if state["renaming"] is not None else None
    model.layers_panel_selection = [tuple(p) for p in state["panel_selection"]]


def _check_layers_panel_state(model: Model, want: dict, label: str) -> None:
    assert sorted(list(p) for p in model.layers_collapsed) == sorted(want["collapsed"]), f"{label}: collapsed"
    assert [list(p) for p in model.layers_isolation_stack] == want["isolation_stack"], f"{label}: isolation_stack"
    got_ren = list(model.layers_renaming) if model.layers_renaming is not None else None
    assert got_ren == want["renaming"], f"{label}: renaming"
    assert [list(p) for p in model.layers_panel_selection] == want["panel_selection"], f"{label}: panel_selection"


@pytest.mark.parametrize("case", _PANEL_STATE_CORPUS["cases"], ids=lambda c: c["name"])
def test_layers_drop_panel_state(case):
    with open(os.path.join(_FIXTURES, "svg", _PANEL_STATE_CORPUS["setup_svg"]), encoding="utf-8") as f:
        model = Model(svg_to_document(f.read()))
    _seed_layers_panel_state(model, case["before"])
    dragged = [tuple(p) for p in case["dragged"]]
    got = drop_landing(model.document, dragged, tuple(case["row"]), case["at"], False)
    assert got is not None and got.refused is None
    _apply(model, {"op": "move_elements", "paths": case["dragged"], "parent": list(got.parent), "index": got.index})
    _check_layers_panel_state(model, case["after"], case["name"])


@pytest.mark.parametrize("case", _PANEL_STATE_CORPUS["op_cases"], ids=lambda c: c["name"])
def test_layers_panel_state_through_ops_and_undo(case):
    with open(os.path.join(_FIXTURES, "svg", _PANEL_STATE_CORPUS["setup_svg"]), encoding="utf-8") as f:
        model = Model(svg_to_document(f.read()))
    for op in case.get("setup_ops", []):
        _apply(model, op)
    _seed_layers_panel_state(model, case["before"])
    if "op" in case:
        _apply(model, case["op"])
    else:
        dragged = [tuple(p) for p in case["dragged"]]
        got = drop_landing(model.document, dragged, tuple(case["row"]), case["at"], False)
        assert got is not None and got.refused is None
        _apply(model, {"op": "move_elements", "paths": case["dragged"], "parent": list(got.parent), "index": got.index})
    _check_layers_panel_state(model, case["after"], f"{case['name']} after")
    if "after_undo" in case:
        model.undo()
        _check_layers_panel_state(model, case["after_undo"], f"{case['name']} after_undo")
    if "after_redo" in case:
        model.redo()
        _check_layers_panel_state(model, case["after_redo"], f"{case['name']} after_redo")


def _two_rects_and_group_doc(x2: float = 10.0):
    from document.document import Document, ElementSelection, Selection
    from geometry.element import Fill, Group, Layer, Rect, RgbColor
    red = Fill(color=RgbColor(255, 0, 0))
    r1 = Rect(x=0.0, y=0.0, width=20.0, height=20.0, fill=red)
    r2 = Rect(x=x2, y=0.0, width=20.0, height=20.0, fill=red)
    grp = Group(children=(Rect(x=80.0, y=0.0, width=10.0, height=10.0, fill=red),))
    layer = Layer(name="L1", children=(r1, r2, grp))
    sel = Selection((ElementSelection.all((0, 0)), ElementSelection.all((0, 1))))
    return Document(layers=(layer,), selection=sel)


def test_boolean_and_compound_commands_carry_layers_panel_state():
    from panels.boolean_apply import (
        apply_destructive_boolean,
        apply_expand_compound_shape,
        apply_make_compound_shape,
        apply_release_compound_shape,
    )

    # 1. Destructive union + undo + redo
    m_bool = Model(_two_rects_and_group_doc(x2=10.0))
    m_bool.layers_collapsed = {(0, 2)}
    m_bool.layers_isolation_stack = [(0,), (0, 2)]
    m_bool.layers_renaming = (0, 2, 0)
    m_bool.layers_panel_selection = [(0, 0), (0, 2)]
    apply_destructive_boolean(m_bool, "union")
    assert m_bool.layers_collapsed == {(0, 1)}, "union shifts collapsed group"
    assert m_bool.layers_isolation_stack == [(0,), (0, 1)]
    assert m_bool.layers_renaming == (0, 1, 0)
    assert m_bool.layers_panel_selection == [(0, 1)], "consumed operand leaves selection"
    m_bool.undo()
    assert m_bool.layers_collapsed == {(0, 2)}, "undo restores collapsed group"
    assert m_bool.layers_isolation_stack == [(0,), (0, 2)]
    assert m_bool.layers_renaming == (0, 2, 0)
    assert m_bool.layers_panel_selection == [(0, 2)]
    m_bool.redo()
    assert m_bool.layers_collapsed == {(0, 1)}, "redo shifts collapsed group again"
    assert m_bool.layers_isolation_stack == [(0,), (0, 1)]
    assert m_bool.layers_renaming == (0, 1, 0)
    assert m_bool.layers_panel_selection == [(0, 1)]

    # 2. Make Compound Shape + Release Compound Shape + undo + redo
    m_cmp = Model(_two_rects_and_group_doc(x2=10.0))
    m_cmp.layers_collapsed = {(0, 2)}
    m_cmp.layers_isolation_stack = [(0,), (0, 2)]
    m_cmp.layers_renaming = (0, 2, 0)
    m_cmp.layers_panel_selection = [(0, 0), (0, 2)]
    apply_make_compound_shape(m_cmp)
    assert m_cmp.layers_collapsed == {(0, 1)}, "make_compound shifts collapsed group"
    assert m_cmp.layers_isolation_stack == [(0,), (0, 1)]
    assert m_cmp.layers_renaming == (0, 1, 0)
    assert m_cmp.layers_panel_selection == [(0, 1)]

    m_cmp.layers_panel_selection = [(0, 0), (0, 1)]
    apply_release_compound_shape(m_cmp)
    assert m_cmp.layers_collapsed == {(0, 2)}, "release shifts collapsed group back"
    assert m_cmp.layers_isolation_stack == [(0,), (0, 2)]
    assert m_cmp.layers_renaming == (0, 2, 0)
    assert m_cmp.layers_panel_selection == [(0, 2)], "released compound leaves selection"
    m_cmp.layers_panel_selection = [(0, 0), (0, 2)]
    m_cmp.undo()
    assert m_cmp.layers_collapsed == {(0, 1)}, "undo of release shifts collapsed group"
    assert m_cmp.layers_isolation_stack == [(0,), (0, 1)]
    assert m_cmp.layers_renaming == (0, 1, 0)
    assert m_cmp.layers_panel_selection == [(0, 1)], "released part leaves selection on undo"
    m_cmp.redo()
    assert m_cmp.layers_collapsed == {(0, 2)}, "redo of release shifts collapsed group"
    assert m_cmp.layers_isolation_stack == [(0,), (0, 2)]
    assert m_cmp.layers_renaming == (0, 2, 0)
    assert m_cmp.layers_panel_selection == [(0, 2)]

    # 3. Expand Compound Shape (disjoint operands -> 2 polygons, shifts later sibling) + undo + redo
    m_exp = Model(_two_rects_and_group_doc(x2=40.0))
    apply_make_compound_shape(m_exp)
    m_exp.layers_collapsed = {(0, 1)}
    m_exp.layers_isolation_stack = [(0,), (0, 1)]
    m_exp.layers_renaming = (0, 1, 0)
    m_exp.layers_panel_selection = [(0, 0), (0, 1)]
    apply_expand_compound_shape(m_exp)
    assert m_exp.layers_collapsed == {(0, 2)}, "expand (1->2) shifts collapsed group"
    assert m_exp.layers_isolation_stack == [(0,), (0, 2)]
    assert m_exp.layers_renaming == (0, 2, 0)
    assert m_exp.layers_panel_selection == [(0, 2)], "expanded compound leaves selection"
    m_exp.undo()
    assert m_exp.layers_collapsed == {(0, 1)}, "undo of expand restores collapsed group"
    assert m_exp.layers_isolation_stack == [(0,), (0, 1)]
    assert m_exp.layers_renaming == (0, 1, 0)
    assert m_exp.layers_panel_selection == [(0, 1)]
    m_exp.redo()
    assert m_exp.layers_collapsed == {(0, 2)}, "redo of expand shifts collapsed group"
    assert m_exp.layers_isolation_stack == [(0,), (0, 2)]
    assert m_exp.layers_renaming == (0, 2, 0)
    assert m_exp.layers_panel_selection == [(0, 2)]
