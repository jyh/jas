"""Scale apply law and TransformedElem wrapping (reference arm).

Mirrors Rust's ``wrap_scale_tests`` in ``jas_dioxus/src/document/op_apply.rs``
and ``effects.rs``'s ``doc.scale.apply`` / ``drag_to_scale_factors`` for every
branch the four ``transform_options_actions.json`` corpus cases (dialog confirms
on plain rects) do not reach:

(a) A scaled leaf becomes a TransformedElem wrapper around the untouched
    element, with a partial selection entry promoted to whole.
(b) Scale Corners OFF divides the child's rx/ry on both a new wrapper and an
    absorbed wrapper.
(c) An existing wrapper with the same flag and at most a translation own
    transform absorbs the scale as S * T * M (own transform cleared); a
    different flag or non-translation own transform nests.
(d) A layer path (length 1) wraps each of its children, never the layer.
(e) ``drag_to_scale_factors`` computes per-axis ratios, guards |press - pivot|
    < 1e-9 as 1.0, and applies the signed geometric mean under Shift.
(f) ``doc.scale.apply`` lets an explicit spec flag beat ``state.scale_strokes``
    and treats a non-bool state value as the default (True for strokes).
(g) An identity scale (sx=1, sy=1) with copy and journal adds no element and
    no undo step.
(h) The unjournaled preview path passes both ``copy`` and ``wrap`` through.
(i) The drag form uses ``state.transform_reference_point`` as its pivot.
(j) ``drag_to_scale_factors`` applies the 1e-9 guard on y alone.
(k) Shift with a zero product gives ``+0.0`` (positive sign) on both axes.
(l) Any non-translation own-transform entry (a, b, c, d) forces nesting.
(m) An absorbed wrapper with ``transform=None`` composes ``S * M`` cleanly.
(n) Non-bool ``state.scale_corners`` falls back to False in ``doc.scale.apply``.
(o) Explicit spec ``scale_corners`` beats ``state.scale_corners``.
(p) Unjournaled preview honors ``state.transform_reference_point``.
(q) Drag form forwards ``shift`` to ``drag_to_scale_factors``.
(r) Drag form passes ``press_y`` and ``(rx, ry)`` to ``drag_to_scale_factors``.
(s) Journaled ``apply_scale`` records ``scale_corners=True`` on the op.
(t) Unjournaled preview forwards ``scale_corners=True``.
(u) Unjournaled preview forwards ``scale_strokes=False``.
"""

from __future__ import annotations

import json
import dataclasses
import math
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path
from workspace_interpreter.transform_law import drag_to_scale_factors

_op_layer_on_path()

from document.document import Document, ElementSelection, Selection, _SelectionAll
from document.op_apply import corner_compensation, wrap_scale_over_paths
from geometry.element import Color, Fill, Layer, Rect, Stroke, Transform, TransformedElem
from geometry.test_json import document_to_test_json

ROOT = pathlib.Path(__file__).resolve().parents[2]
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))


def _rounded(
    elem_id: str = "r",
    *,
    x: float = 0.0,
    y: float = 0.0,
    w: float = 10.0,
    h: float = 10.0,
    rx: float = 2.0,
    ry: float = 2.0,
    stroke_width: float | None = 1.0,
) -> Rect:
    stroke = Stroke(color=Color.BLACK, width=stroke_width) if stroke_width is not None else None
    return Rect(
        x=x,
        y=y,
        width=w,
        height=h,
        rx=rx,
        ry=ry,
        fill=Fill(color=Color.BLACK),
        stroke=stroke,
        id=elem_id,
    )


def _doc_of(children, selection) -> Document:
    return Document(
        layers=(Layer(children=tuple(children), name="L"),),
        selected_layer=0,
        selection=Selection.of(selection),
    )


def _store_with(
    elements,
    selected: list[int] = (0,),
    *,
    state_overrides: dict | None = None,
) -> StateStore:
    doc = _doc_of(elements, [ElementSelection.all((0, i)) for i in selected])
    store = StateStore(
        defaults=state_defaults(W["state"]),
        document=json.loads(document_to_test_json(doc)),
    )
    for pid, spec in W["panels"].items():
        store.init_panel(pid, panel_state_defaults(spec))
    if state_overrides:
        for k, v in state_overrides.items():
            store.set(k, v)
    # Build the held Model before the batch so undo state reflects only the run.
    store._held_model()
    return store


def _run(store: StateStore, effects: list, ctx: dict | None = None) -> None:
    diagnostics: list = []
    run_effects(
        effects,
        ctx or {},
        store,
        actions=W["actions"],
        dialogs=W["dialogs"],
        diagnostics=diagnostics,
    )
    store._held_model().commit_txn()
    unknown = [d for d in diagnostics if d.get("reason") == "unknown_effect"]
    assert not unknown, f"unexpected unknown_effect diagnostics: {unknown}"


# (a) After Rust's `a_scaled_leaf_becomes_a_wrapper_around_the_untouched_element`.
@pytest.mark.parametrize("scale_strokes", [False, True])
def test_a_scaled_leaf_becomes_a_wrapper_around_the_untouched_element(scale_strokes):
    leaf = _rounded("r")
    doc = _doc_of([leaf], [ElementSelection.partial((0, 0), [1])])
    s = Transform.scale(1.5, 1.5)
    out = wrap_scale_over_paths(doc, [(0, 0)], s, scale_strokes, None)
    w = out.get_element((0, 0))
    assert isinstance(w, TransformedElem)
    assert w.child == dataclasses.replace(leaf, id=None)
    assert (w.matrix, w.scale_strokes, w.transform, w.id) == (s, scale_strokes, None, "r")
    # ElementSelection.__eq__ compares path only; check (path, type(kind)) explicitly.
    assert [(es.path, type(es.kind)) for es in out.selection] == [((0, 0), _SelectionAll)]


# (b) After Rust's `corners_off_divides_the_childs_radii`, new and absorbed.
def test_b_corners_off_divides_the_childs_radii():
    rect = _rounded("r", rx=1.0, ry=0.5)
    s = Transform.scale(2.0, 4.0)
    corners = corner_compensation(2.0, 4.0, False)

    # New wrapper.
    doc_new = _doc_of([rect], [ElementSelection.all((0, 0))])
    out_new = wrap_scale_over_paths(doc_new, [(0, 0)], s, False, corners)
    w_new = out_new.get_element((0, 0))
    assert isinstance(w_new, TransformedElem)
    assert isinstance(w_new.child, Rect)
    assert (w_new.child.rx, w_new.child.ry) == (pytest.approx(0.5), pytest.approx(0.125))

    # Absorbed wrapper.
    existing = TransformedElem(child=rect, matrix=Transform.scale(1.5, 1.5), scale_strokes=False)
    doc_abs = _doc_of([existing], [ElementSelection.all((0, 0))])
    out_abs = wrap_scale_over_paths(doc_abs, [(0, 0)], s, False, corners)
    w_abs = out_abs.get_element((0, 0))
    assert isinstance(w_abs, TransformedElem)
    assert isinstance(w_abs.child, Rect)
    assert (w_abs.child.rx, w_abs.child.ry) == (pytest.approx(0.5), pytest.approx(0.125))


# (c) After Rust's `a_wrapper_absorbs_a_matching_scale_and_otherwise_is_wrapped_again`.
@pytest.mark.parametrize("scale_strokes", [False, True])
def test_c_wrapper_absorbs_matching_scale_and_otherwise_nests(scale_strokes):
    m = Transform.scale(2.0, 3.0)
    t = Transform.translate(5.0, 7.0)
    s = Transform.scale(1.5, 1.5)
    leaf = _rounded("r")

    # Same flag, translation own transform -> absorbs as S * T * M, own transform None.
    w = TransformedElem(child=leaf, matrix=m, scale_strokes=scale_strokes, transform=t)
    doc = _doc_of([w], [ElementSelection.all((0, 0))])
    out = wrap_scale_over_paths(doc, [(0, 0)], s, scale_strokes, None)
    absorbed = out.get_element((0, 0))
    assert isinstance(absorbed, TransformedElem)
    assert absorbed.child == leaf
    assert absorbed.matrix == s.multiply(t).multiply(m)
    assert absorbed.transform is None
    assert absorbed.scale_strokes is scale_strokes

    # Opposite flag -> nests.
    out_other = wrap_scale_over_paths(doc, [(0, 0)], s, not scale_strokes, None)
    outer = out_other.get_element((0, 0))
    assert isinstance(outer, TransformedElem)
    assert (outer.matrix, outer.scale_strokes) == (s, not scale_strokes)
    assert isinstance(outer.child, TransformedElem)
    assert outer.child == w

    # Non-translation own transform (rotate 30) -> nests.
    rot = TransformedElem(
        child=leaf, matrix=m, scale_strokes=scale_strokes, transform=Transform.rotate(30.0)
    )
    doc_rot = _doc_of([rot], [ElementSelection.all((0, 0))])
    out_rot = wrap_scale_over_paths(doc_rot, [(0, 0)], s, scale_strokes, None)
    outer_rot = out_rot.get_element((0, 0))
    assert isinstance(outer_rot, TransformedElem)
    assert isinstance(outer_rot.child, TransformedElem)
    assert outer_rot.child == rot


# (d) A layer's path wraps each of its children, never the layer.
def test_d_layer_path_wraps_each_child_never_the_layer():
    r1 = _rounded("r1")
    r2 = _rounded("r2")
    doc = _doc_of([r1, r2], [ElementSelection.all((0,))])
    s = Transform.scale(2.0, 2.0)
    out = wrap_scale_over_paths(doc, [(0,)], s, True, None)
    assert isinstance(out.layers[0], Layer)
    assert len(out.layers[0].children) == 2
    for child, orig in zip(out.layers[0].children, (r1, r2)):
        assert isinstance(child, TransformedElem)
        assert child.id == orig.id
        assert child.child == dataclasses.replace(orig, id=None)
        assert child.matrix == s
        assert child.scale_strokes is True


# (e) drag_to_scale_factors: ratios, 1e-9 guard, and Shift signed geometric mean.
def test_e_drag_to_scale_factors():
    assert drag_to_scale_factors(10.0, 10.0, 20.0, 30.0, 0.0, 0.0, False) == (
        pytest.approx(2.0),
        pytest.approx(3.0),
    )
    # Press on pivot's x -> 1.0 on x (1e-9 guard avoids division by zero).
    assert drag_to_scale_factors(0.0, 10.0, 20.0, 30.0, 0.0, 0.0, False) == (
        pytest.approx(1.0),
        pytest.approx(3.0),
    )
    # Shift -> signed sqrt(|sx * sy|) on both axes.
    root6 = math.sqrt(6.0)
    assert drag_to_scale_factors(10.0, 10.0, 20.0, 30.0, 0.0, 0.0, True) == (
        pytest.approx(root6),
        pytest.approx(root6),
    )
    assert drag_to_scale_factors(10.0, 10.0, -20.0, 30.0, 0.0, 0.0, True) == (
        pytest.approx(-root6),
        pytest.approx(-root6),
    )


# (f) Spec flag beats state.scale_strokes, and a non-bool state falls back to True.
def test_f_scale_strokes_spec_override_and_non_bool_state_fallback():
    store_override = _store_with(
        [_rounded("r", stroke_width=2.0)],
        state_overrides={"scale_strokes": False},
    )
    _run(store_override, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "scale_strokes": True,
            "journal": True,
        },
    }])
    c1 = store_override._held_model().document.layers[0].children[0]
    assert isinstance(c1, Rect)
    assert c1.stroke is not None and c1.stroke.width == pytest.approx(2.0)

    store_nonbool = _store_with(
        [_rounded("r", stroke_width=2.0)],
        state_overrides={"scale_strokes": ""},
    )
    _run(store_nonbool, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "journal": True,
        },
    }])
    c2 = store_nonbool._held_model().document.layers[0].children[0]
    assert isinstance(c2, Rect)
    assert c2.stroke is not None and c2.stroke.width == pytest.approx(2.0)


# (g) Identity scale with copy and journal adds no element and no undo step.
def test_g_identity_scale_with_copy_and_journal_is_noop():
    store = _store_with([_rounded("r")])
    _run(store, [{
        "doc.scale.apply": {
            "sx": 1.0,
            "sy": 1.0,
            "copy": True,
            "journal": True,
        },
    }])
    model = store._held_model()
    assert len(model.document.layers[0].children) == 1
    assert not model.can_undo


# (h) Preview path (copy and wrap, no journal) leaves original and adds one wrapper.
def test_h_preview_path_copy_and_wrap_without_journal():
    orig = _rounded("r")
    store = _store_with([orig])
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "copy": True,
            "wrap": True,
            "journal": False,
        },
    }])
    children = store._held_model().document.layers[0].children
    assert len(children) == 2
    assert children[0] == orig
    assert isinstance(children[1], TransformedElem)
    assert isinstance(children[1].child, Rect)


# (i) Drag form uses state.transform_reference_point as pivot.
def test_i_drag_form_uses_transform_reference_point():
    store = _store_with(
        [_rounded("r", x=10.0, y=10.0, w=10.0, h=10.0)],
        state_overrides={"transform_reference_point": [0.0, 0.0]},
    )
    _run(store, [{
        "doc.scale.apply": {
            "press_x": 10.0,
            "press_y": 10.0,
            "cursor_x": 20.0,
            "cursor_y": 30.0,
            "shift": False,
            "copy": False,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert c.transform is not None
    assert (
        c.transform.a,
        c.transform.b,
        c.transform.c,
        c.transform.d,
        c.transform.e,
        c.transform.f,
    ) == pytest.approx((2.0, 0.0, 0.0, 3.0, 0.0, 0.0))


# (j) drag_to_scale_factors applies the 1e-9 guard on y alone.
def test_j_drag_to_scale_factors_guards_y_axis_alone():
    assert drag_to_scale_factors(10.0, 0.0, 20.0, 30.0, 0.0, 0.0, False) == (
        pytest.approx(2.0),
        pytest.approx(1.0),
    )


# (k) Shift with a zero product yields positive zero (+0.0) on both axes.
def test_k_drag_to_scale_factors_shift_zero_product_is_positive_zero():
    sx, sy = drag_to_scale_factors(10.0, 10.0, 0.0, 30.0, 0.0, 0.0, True)
    assert (sx, sy) == (pytest.approx(0.0), pytest.approx(0.0))
    assert math.copysign(1.0, sx) == 1.0
    assert math.copysign(1.0, sy) == 1.0


# (l) Any single non-translation own-transform entry (a, b, c, d) forces nesting.
@pytest.mark.parametrize(
    "own",
    [
        Transform(a=2.0),
        Transform(b=0.5),
        Transform(c=0.5),
        Transform(d=2.0),
    ],
    ids=["a", "b", "c", "d"],
)
def test_l_non_translation_own_transform_entry_nests(own):
    leaf = _rounded("r")
    w = TransformedElem(
        child=leaf,
        matrix=Transform.scale(2.0, 3.0),
        scale_strokes=False,
        transform=own,
    )
    doc = _doc_of([w], [ElementSelection.all((0, 0))])
    s = Transform.scale(1.5, 1.5)
    out = wrap_scale_over_paths(doc, [(0, 0)], s, False, None)
    outer = out.get_element((0, 0))
    assert isinstance(outer, TransformedElem)
    assert outer.child == w
    assert outer.matrix == s


# (m) Absorbed wrapper with no own transform composes S * M cleanly.
def test_m_absorbed_wrapper_with_no_own_transform():
    leaf = _rounded("r")
    m = Transform.scale(2.0, 3.0)
    w = TransformedElem(child=leaf, matrix=m, scale_strokes=True, transform=None)
    doc = _doc_of([w], [ElementSelection.all((0, 0))])
    s = Transform.scale(1.5, 1.5)
    out = wrap_scale_over_paths(doc, [(0, 0)], s, True, None)
    absorbed = out.get_element((0, 0))
    assert isinstance(absorbed, TransformedElem)
    assert absorbed.child == leaf
    assert absorbed.matrix == s.multiply(m)
    assert absorbed.transform is None


# (n) Non-bool state.scale_corners falls back to False.
def test_n_non_bool_state_scale_corners_falls_back_to_false():
    store = _store_with(
        [_rounded("r", rx=2.0, ry=2.0)],
        state_overrides={"scale_corners": ""},
    )
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert (c.rx, c.ry) == (pytest.approx(1.0), pytest.approx(1.0))


# (o) Explicit spec scale_corners beats state.scale_corners.
def test_o_spec_scale_corners_overrides_state():
    store = _store_with(
        [_rounded("r", rx=2.0, ry=2.0)],
        state_overrides={"scale_corners": True},
    )
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "scale_corners": False,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert (c.rx, c.ry) == (pytest.approx(1.0), pytest.approx(1.0))


# (p) Unjournaled preview honors state.transform_reference_point.
def test_p_preview_path_uses_transform_reference_point():
    store = _store_with(
        [_rounded("r", x=10.0, y=10.0, w=10.0, h=10.0)],
        state_overrides={"transform_reference_point": [0.0, 0.0]},
    )
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 3.0,
            "journal": False,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert c.transform is not None
    assert (
        c.transform.a,
        c.transform.b,
        c.transform.c,
        c.transform.d,
        c.transform.e,
        c.transform.f,
    ) == pytest.approx((2.0, 0.0, 0.0, 3.0, 0.0, 0.0))


# (q) Drag form forwards shift to drag_to_scale_factors.
def test_q_drag_form_forwards_shift():
    store = _store_with(
        [_rounded("r", x=10.0, y=10.0, w=10.0, h=10.0)],
        state_overrides={"transform_reference_point": [0.0, 0.0]},
    )
    _run(store, [{
        "doc.scale.apply": {
            "press_x": 10.0,
            "press_y": 10.0,
            "cursor_x": 20.0,
            "cursor_y": 30.0,
            "shift": True,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert c.transform is not None
    root6 = math.sqrt(6.0)
    assert (
        c.transform.a,
        c.transform.b,
        c.transform.c,
        c.transform.d,
        c.transform.e,
        c.transform.f,
    ) == pytest.approx((root6, 0.0, 0.0, root6, 0.0, 0.0))


# (r) Drag form passes press_y and (rx, ry) in order to drag_to_scale_factors.
def test_r_drag_form_reads_press_y_and_pivot_order():
    store = _store_with(
        [_rounded("r", x=10.0, y=10.0, w=10.0, h=10.0)],
        state_overrides={"transform_reference_point": [0.0, 5.0]},
    )
    _run(store, [{
        "doc.scale.apply": {
            "press_x": 10.0,
            "press_y": 15.0,
            "cursor_x": 20.0,
            "cursor_y": 30.0,
            "shift": False,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert c.transform is not None
    assert (
        c.transform.a,
        c.transform.b,
        c.transform.c,
        c.transform.d,
        c.transform.e,
        c.transform.f,
    ) == pytest.approx((2.0, 0.0, 0.0, 2.5, 0.0, -7.5))


# (s) Journaled apply_scale records scale_corners=True on the op.
def test_s_journaled_apply_scale_records_scale_corners_true():
    store = _store_with([_rounded("r", rx=2.0, ry=2.0)])
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "scale_corners": True,
            "journal": True,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert (c.rx, c.ry) == (pytest.approx(2.0), pytest.approx(2.0))


# (t) Unjournaled preview forwards scale_corners=True.
def test_t_preview_path_forwards_scale_corners_true():
    store = _store_with([_rounded("r", rx=2.0, ry=2.0)])
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "scale_corners": True,
            "journal": False,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert (c.rx, c.ry) == (pytest.approx(2.0), pytest.approx(2.0))


# (u) Unjournaled preview forwards scale_strokes=False.
def test_u_preview_path_forwards_scale_strokes_false():
    store = _store_with([_rounded("r", stroke_width=2.0)])
    _run(store, [{
        "doc.scale.apply": {
            "sx": 2.0,
            "sy": 2.0,
            "scale_strokes": False,
            "journal": False,
        },
    }])
    c = store._held_model().document.layers[0].children[0]
    assert isinstance(c, Rect)
    assert c.stroke is not None and c.stroke.width == pytest.approx(1.0)
