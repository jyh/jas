"""Transform-tool apply law (Rotate / Shear + document preview, reference arm).

Covers every branch that the two ``transform_options_actions.json`` corpus cases
(which confirm on a single plain rect with no pivot set, no dialog open, and no
copy) do not reach:

(a) A rotate drag turns the way the cursor went (press minus cursor in y-down).
(b) A Shift shear drag mostly along x constrains to horizontal shear.
(c) A custom-axis shear drag measures perpendicular displacement along (-ay, ax).
(d) ``state.transform_reference_point`` overrides the selection-centre pivot.
(e) A symbol instance rotates around its resolved drawn bounds, not the origin.
(f) Confirm with ``copy: true`` transforms a duplicate and leaves the original.
(g) Dialog preview journals nothing and Cancel restores the pre-dialog document.
(h) Confirm after repeated previews does not compound and undoes in one step.
(i) Shear confirm reads its ``axis`` argument (vertical vs horizontal).
(j) A zero angle with ``copy: true`` copies nothing and journals nothing.
(k) Shear confirm with no ``axis`` passes ``""`` (identity transform, points stay put).
(l) ``shear_transform`` defaults absent or non-string ``axis`` to horizontal, and keeps ``""`` as identity.
(m) A Shift rotate drag between 45-degree ticks snaps to the nearest tick.
(n) ``drag_to_rotate_angle`` with Shift rounds half-ticks away from zero on both signs.
(o) A Shift shear drag mostly along y constrains to vertical shear.
(p) A rotate drag honours ``state.transform_reference_point`` as its pivot.
(q) A Shift shear drag honours ``state.transform_reference_point`` as its pivot.
(r) Preview re-renders ``store.document()``, and ``close_dialog`` re-renders the restore and clears the snapshot.
(s) Shear confirm with ``axis: "custom"`` honours ``axis_angle``.
(t) A custom-axis shear drag computes ``axis_angle`` from the press-to-pivot vector.
(u) Unjournaled ``doc.rotate.apply`` with ``copy: true`` duplicates, transforms, and re-renders ``store.document()``.
(v) ``transform_reference_point`` rejects booleans in either coordinate and falls back to selection centre.
(w) ``doc.shear.apply`` with ``angle`` alone (no ``axis``) takes the drag form.
"""

from __future__ import annotations

import json
import math
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path
from workspace_interpreter.transform_law import drag_to_rotate_angle, drag_to_shear_params

_op_layer_on_path()

from document.document import Document, ElementSelection, Selection
from geometry.element import Color, Fill, Layer, Rect, ReferenceElem
from geometry.test_json import document_to_test_json

ROOT = pathlib.Path(__file__).resolve().parents[2]
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))


def _rect(x: float = 0.0, y: float = 0.0, w: float = 100.0, h: float = 40.0, *,
          elem_id: str | None = None) -> Rect:
    return Rect(x=x, y=y, width=w, height=h, fill=Fill(color=Color.BLACK), id=elem_id)


def _store_with(
    elements,
    selected: list[int] = (0,),
    *,
    symbols: list | None = None,
    ref_point: list[float] | None = None,
) -> StateStore:
    layer = Layer(children=tuple(elements), name="L")
    sel = Selection.of([ElementSelection.all((0, i)) for i in selected])
    doc = Document(
        layers=(layer,),
        selected_layer=0,
        selection=sel,
        symbols=tuple(symbols) if symbols else (),
    )
    store = StateStore(
        defaults=state_defaults(W["state"]),
        document=json.loads(document_to_test_json(doc)),
    )
    for pid, spec in W["panels"].items():
        store.init_panel(pid, panel_state_defaults(spec))
    if ref_point is not None:
        store.set("transform_reference_point", list(ref_point))
    # Build the held Model before any batch so undo history tracks only the run.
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


def _dispatch(store: StateStore, action: str, params: dict | None = None) -> None:
    effects = W["actions"][action]["effects"]
    _run(store, effects, {"param": dict(params or {})})


def _first_child(store: StateStore):
    return store._held_model().document.layers[0].children[0]


# (a) A rotate drag turns the way the cursor went (press minus cursor).
def test_a_rotate_drag_follows_cursor():
    store = _store_with([_rect()], ref_point=[50.0, 20.0])
    _run(store, [{
        "doc.rotate.apply": {
            "press_x": 100.0,
            "press_y": 20.0,
            "cursor_x": 50.0,
            "cursor_y": 70.0,
            "shift": False,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 20.0)
    assert x == pytest.approx(50.0)
    assert y == pytest.approx(70.0)
    assert store._held_model().can_undo


# (b) A Shift shear drag mostly along x is horizontal and widens the bbox.
def test_b_shift_shear_drag_mostly_horizontal():
    store = _store_with([_rect()], ref_point=[50.0, 20.0])
    _run(store, [{
        "doc.shear.apply": {
            "press_x": 50.0,
            "press_y": 60.0,
            "cursor_x": 90.0,
            "cursor_y": 60.0,
            "shift": True,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    corners = [t.apply_point(x, y) for x, y in ((0, 0), (100, 0), (100, 40), (0, 40))]
    xs = [p[0] for p in corners]
    ys = [p[1] for p in corners]
    assert min(xs) == pytest.approx(-20.0)
    assert max(xs) - min(xs) == pytest.approx(140.0)
    assert max(ys) - min(ys) == pytest.approx(40.0)


# (c) The custom-axis drag reads the perpendicular displacement.
def test_c_custom_axis_shear_drag_reads_perpendicular():
    angle, axis, axis_angle = drag_to_shear_params(100.0, 20.0, 100.0, 40.0, 50.0, 20.0, False)
    assert angle == pytest.approx(math.degrees(math.atan(-0.4)))
    assert axis == "custom"
    assert axis_angle == pytest.approx(0.0)


# (d) The dialog's pivot is the point it was opened for, not the tool's own.
def test_d_rotate_confirm_works_about_the_dialogs_point():
    store = _store_with([_rect()], ref_point=[7.0, 9.0])
    _dispatch(store, "rotate_options_confirm",
              {"angle": 90, "preview": False, "copy": False, "about_x": 0, "about_y": 0})
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 20.0)
    assert x == pytest.approx(20.0)
    assert y == pytest.approx(-100.0)


# (d2) Opened from the toolbar it has no point: the middle, whatever the tool's is.
def test_d2_rotate_confirm_without_a_point_works_about_the_middle():
    turned = []
    for ref_point in (None, [0.0, 0.0]):
        store = _store_with([_rect()], ref_point=ref_point)
        _dispatch(store, "rotate_options_confirm",
                  {"angle": 90, "preview": False, "copy": False, "about_x": None, "about_y": None})
        turned.append(_first_child(store).transform.apply_point(100.0, 20.0))
    assert turned[0] == pytest.approx(turned[1])


# (e) A symbol instance turns about its resolved drawn bounds.
def test_e_symbol_instance_rotates_about_drawn_center():
    master = _rect(5.0, 7.0, 10.0, 20.0, elem_id="m1")
    instance = ReferenceElem(target="m1")
    store = _store_with([instance], symbols=[master])
    _dispatch(store, "rotate_options_confirm", {"angle": 180, "preview": False, "copy": False})
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(10.0, 17.0)
    assert x == pytest.approx(10.0)
    assert y == pytest.approx(17.0)


# (f) Copy turns a duplicate and leaves the original untouched.
def test_f_rotate_confirm_copy_transforms_duplicate():
    store = _store_with([_rect()])
    _dispatch(store, "rotate_options_confirm", {"angle": 90, "preview": False, "copy": True})
    children = store._held_model().document.layers[0].children
    assert len(children) == 2
    assert children[0].transform is None
    assert children[1].transform is not None


# (g) Preview journals nothing and Cancel restores the pre-dialog document.
def test_g_preview_journals_nothing_and_cancel_restores():
    store = _store_with([_rect()])
    _run(store, [{"open_dialog": {"id": "rotate_options"}}])
    _run(store, [{"set": {"dialog.angle": 30}}])
    assert _first_child(store).transform is not None
    assert not store._held_model().can_undo
    _run(store, [{"close_dialog": None}])
    assert _first_child(store).transform is None
    assert not store._held_model().can_undo


# (h) Confirm after repeated previews does not compound and undoes in one step.
def test_h_confirm_after_previews_does_not_compound():
    store = _store_with([_rect()])
    _run(store, [{"open_dialog": {"id": "rotate_options"}}])
    _run(store, [{"set": {"dialog.angle": 30}}])
    _run(store, [{"set": {"dialog.angle": 30}}])
    _dispatch(store, "rotate_options_confirm", {"angle": 30, "preview": True, "copy": False})

    plain = _store_with([_rect()])
    _dispatch(plain, "rotate_options_confirm", {"angle": 30, "preview": False, "copy": False})

    assert store._held_model().document.layers == plain._held_model().document.layers
    model = store._held_model()
    assert model.can_undo
    model.undo()
    assert model.document.layers[0].children[0].transform is None


# (i) Shear confirm reads its axis argument.
def test_i_shear_confirm_reads_vertical_axis():
    store = _store_with([_rect()])
    _dispatch(store, "shear_options_confirm", {
        "angle": 45,
        "axis": "vertical",
        "axis_angle": 0,
        "preview": False,
        "copy": False,
    })
    t = _first_child(store).transform
    assert t is not None
    x1, y1 = t.apply_point(100.0, 20.0)
    x2, y2 = t.apply_point(0.0, 20.0)
    assert x1 == pytest.approx(100.0)
    assert y1 == pytest.approx(-30.0)
    assert x2 == pytest.approx(0.0)
    assert y2 == pytest.approx(70.0)


# (j) A zero angle with copy: true copies nothing and journals nothing.
def test_j_zero_angle_copies_nothing():
    store = _store_with([_rect()])
    _dispatch(store, "rotate_options_confirm", {"angle": 0, "preview": False, "copy": True})
    children = store._held_model().document.layers[0].children
    assert len(children) == 1
    assert not store._held_model().can_undo


# (k) Shear confirm with no axis passes "" (identity; points stay put).
def test_k_shear_confirm_without_axis_is_identity():
    store = _store_with([_rect()])
    _dispatch(store, "shear_options_confirm", {
        "angle": 30,
        "axis_angle": 0,
        "preview": False,
        "copy": False,
    })
    t = _first_child(store).transform
    assert t is not None
    for px, py in ((100.0, 0.0), (0.0, 0.0), (100.0, 40.0)):
        x, y = t.apply_point(px, py)
        assert x == pytest.approx(px)
        assert y == pytest.approx(py)


# (l) shear_transform defaults absent or non-string axis to horizontal, keeps "".
@pytest.mark.parametrize(
    "axis_field,expected_x",
    [
        (None, 100.0 + math.tan(math.radians(30.0)) * 20.0),
        (7, 100.0 + math.tan(math.radians(30.0)) * 20.0),
        ("", 100.0),
    ],
    ids=["absent", "non_string", "empty"],
)
def test_l_shear_transform_op_axis_default(axis_field, expected_x):
    store = _store_with([_rect()])
    op = {
        "op": "shear_transform",
        "angle": 30.0,
        "axis_angle": 0.0,
        "rx": 50.0,
        "ry": 20.0,
    }
    if axis_field is not None:
        op["axis"] = axis_field
    store.apply_op(op)
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 0.0)
    assert x == pytest.approx(expected_x)
    assert y == pytest.approx(0.0)


# (m) A Shift rotate drag between 45-degree ticks snaps to the nearest tick.
def test_m_shift_rotate_drag_snaps_between_ticks():
    store = _store_with([_rect()], ref_point=[0.0, 0.0])
    _run(store, [{
        "doc.rotate.apply": {
            "press_x": 100.0,
            "press_y": 0.0,
            "cursor_x": 100.0,
            "cursor_y": -50.0,
            "shift": True,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 0.0)
    assert x == pytest.approx(100.0 / math.sqrt(2.0))
    assert y == pytest.approx(-100.0 / math.sqrt(2.0))


# (n) Shift rotate snap rounds half-ticks away from zero on both signs.
@pytest.mark.parametrize(
    "c,unshifted,snapped",
    [
        (-0.41421356237309503, 22.5, 45.0),
        (0.41421356237309503, -22.5, -45.0),
    ],
    ids=["positive_half_tick", "negative_half_tick"],
)
def test_n_drag_to_rotate_angle_half_tick_away_from_zero(c, unshifted, snapped):
    assert drag_to_rotate_angle(1.0, 0.0, 1.0, c, 0.0, 0.0, False) == unshifted
    assert drag_to_rotate_angle(1.0, 0.0, 1.0, c, 0.0, 0.0, True) == snapped


# (o) A Shift shear drag mostly along y constrains to vertical shear.
def test_o_shift_shear_drag_mostly_vertical():
    store = _store_with([_rect()], ref_point=[50.0, 20.0])
    _run(store, [{
        "doc.shear.apply": {
            "press_x": 100.0,
            "press_y": 20.0,
            "cursor_x": 100.0,
            "cursor_y": 60.0,
            "shift": True,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x1, y1 = t.apply_point(100.0, 20.0)
    x2, y2 = t.apply_point(0.0, 20.0)
    assert x1 == pytest.approx(100.0)
    assert y1 == pytest.approx(60.0)
    assert x2 == pytest.approx(0.0)
    assert y2 == pytest.approx(-20.0)


# (p) A rotate drag uses state.transform_reference_point as its pivot.
def test_p_rotate_drag_uses_transform_reference_point():
    store = _store_with([_rect()], ref_point=[0.0, 0.0])
    _run(store, [{
        "doc.rotate.apply": {
            "press_x": 100.0,
            "press_y": 0.0,
            "cursor_x": 0.0,
            "cursor_y": 100.0,
            "shift": False,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 0.0)
    assert x == pytest.approx(0.0)
    assert y == pytest.approx(100.0)


# (q) A Shift shear drag uses state.transform_reference_point as its pivot.
def test_q_shift_shear_drag_uses_transform_reference_point():
    store = _store_with([_rect()], ref_point=[0.0, 0.0])
    _run(store, [{
        "doc.shear.apply": {
            "press_x": 100.0,
            "press_y": 40.0,
            "cursor_x": 140.0,
            "cursor_y": 40.0,
            "shift": True,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 40.0)
    assert x == pytest.approx(140.0)
    assert y == pytest.approx(40.0)


# (r) Preview and cancel re-render store.document() and cancel clears snapshot.
def test_r_preview_and_cancel_rerender_document_and_clear_snapshot():
    store = _store_with([_rect()])
    _run(store, [{"open_dialog": {"id": "rotate_options"}}])
    _run(store, [{"set": {"dialog.angle": 30}}])
    assert store.document()["layers"][0]["children"][0]["transform"] is not None
    _run(store, [{"close_dialog": None}])
    assert store.document()["layers"][0]["children"][0]["transform"] is None
    assert not store._held_model().has_preview_snapshot


# (s) Shear confirm with custom axis honours axis_angle.
def test_s_shear_confirm_custom_axis_angle():
    store = _store_with([_rect()])
    _dispatch(store, "shear_options_confirm", {
        "angle": 45,
        "axis": "custom",
        "axis_angle": 90,
        "preview": False,
        "copy": False,
    })
    t = _first_child(store).transform
    assert t is not None
    x1, y1 = t.apply_point(100.0, 20.0)
    x2, y2 = t.apply_point(0.0, 20.0)
    assert x1 == pytest.approx(100.0)
    assert y1 == pytest.approx(70.0)
    assert x2 == pytest.approx(0.0)
    assert y2 == pytest.approx(-30.0)


# (t) A custom-axis shear drag computes CCW axis_angle from press minus pivot.
def test_t_custom_axis_shear_drag_axis_angle():
    angle, axis, axis_angle = drag_to_shear_params(50.0, 70.0, 30.0, 70.0, 50.0, 20.0, False)
    assert angle == pytest.approx(math.degrees(math.atan(-0.4)))
    assert axis == "custom"
    assert axis_angle == pytest.approx(-90.0)


# (t2) Item 296: Shift shear drag tracks the cursor on BOTH sides of the pivot
# (above/below horizontal and left/right vertical).
@pytest.mark.parametrize(
    "press,cursor,want_axis",
    [
        ((0.0, -10.0), (10.0, -10.0), "horizontal"),
        ((0.0, 10.0), (10.0, 10.0), "horizontal"),
        ((10.0, 0.0), (10.0, -10.0), "vertical"),
        ((-10.0, 0.0), (-10.0, -10.0), "vertical"),
        ((10.0, 0.0), (10.0, 10.0), "vertical"),
    ],
)
def test_t2_shift_shear_drag_follows_cursor_all_sides(press, cursor, want_axis):
    from algorithms.transform_apply import shear_matrix
    ang, axis, axis_ang = drag_to_shear_params(press[0], press[1], cursor[0], cursor[1], 0.0, 0.0, True)
    assert axis == want_axis
    x, y = shear_matrix(ang, axis, axis_ang, 0.0, 0.0).apply_point(press[0], press[1])
    assert x == pytest.approx(cursor[0])
    assert y == pytest.approx(cursor[1])


# (t3) What lies level with the pivot does not slide, so a press there leads
# nothing; one nearly level leads no steeper than the options dialog takes.
@pytest.mark.parametrize(
    "press,cursor,shift,want",
    [
        ((40.0, 0.0), (80.0, 0.0), True, 0.0),
        ((0.0, 40.0), (0.0, 80.0), True, 0.0),
        ((0.0, 0.0), (0.0, 40.0), False, 0.0),
        ((40.0, 1.5e-9), (80.0, 0.0), True, -89.9),
        ((40.0, 0.01), (80.0, 0.01), True, -89.9),
        ((40.0, -0.01), (80.0, -0.01), True, 89.9),
        ((40.0, 5.0), (80.0, 5.0), True, math.degrees(math.atan(-8.0))),
    ],
)
def test_t3_shear_drag_level_with_the_pivot(press, cursor, shift, want):
    angle, _, _ = drag_to_shear_params(*press, *cursor, 0.0, 0.0, shift)
    assert angle == pytest.approx(want)


# (u) Unjournaled doc.rotate.apply with copy: true duplicates and re-renders.
def test_u_preview_rotate_copy_duplicates_and_rerenders():
    store = _store_with([_rect()])
    _run(store, [{
        "doc.rotate.apply": {
            "angle": 90,
            "copy": True,
        },
    }])
    children = store._held_model().document.layers[0].children
    assert len(children) == 2
    assert children[0].transform is None
    assert children[1].transform is not None
    assert len(store.document()["layers"][0]["children"]) == 2


# (v) transform_reference_point rejects bools in either coordinate.
@pytest.mark.parametrize(
    "bad_point",
    [
        [True, 5.0],
        [5.0, True],
    ],
    ids=["bool_x", "bool_y"],
)
def test_v_transform_reference_point_rejects_bools(bad_point):
    store = _store_with([_rect()])
    rx, ry = store.transform_reference_point(bad_point)
    assert rx == pytest.approx(50.0)
    assert ry == pytest.approx(20.0)


# (w) doc.shear.apply with angle alone (no axis) runs the drag form.
def test_w_shear_apply_with_angle_without_axis_runs_drag_form():
    store = _store_with([_rect()], ref_point=[0.0, 0.0])
    _run(store, [{
        "doc.shear.apply": {
            "angle": 30,
            "press_x": 100.0,
            "press_y": 40.0,
            "cursor_x": 140.0,
            "cursor_y": 40.0,
            "shift": True,
            "copy": "false",
            "journal": True,
        },
    }])
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 40.0)
    assert x == pytest.approx(140.0)
    assert y == pytest.approx(40.0)
