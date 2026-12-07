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
"""

from __future__ import annotations

import json
import math
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path
from workspace_interpreter.transform_law import drag_to_shear_params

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
    assert angle == pytest.approx(math.degrees(math.atan(0.4)))
    assert axis == "custom"
    assert axis_angle == pytest.approx(0.0)


# (d) The pivot is state.transform_reference_point when set.
def test_d_rotate_confirm_uses_transform_reference_point():
    store = _store_with([_rect()], ref_point=[0.0, 0.0])
    _dispatch(store, "rotate_options_confirm", {"angle": 90, "preview": False, "copy": False})
    t = _first_child(store).transform
    assert t is not None
    x, y = t.apply_point(100.0, 20.0)
    assert x == pytest.approx(20.0)
    assert y == pytest.approx(-100.0)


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
    assert y1 == pytest.approx(70.0)
    assert x2 == pytest.approx(0.0)
    assert y2 == pytest.approx(-30.0)


# (j) A zero angle with copy: true copies nothing and journals nothing.
def test_j_zero_angle_copies_nothing():
    store = _store_with([_rect()])
    _dispatch(store, "rotate_options_confirm", {"angle": 0, "preview": False, "copy": True})
    children = store._held_model().document.layers[0].children
    assert len(children) == 1
    assert not store._held_model().can_undo
