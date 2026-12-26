"""Destructive Boolean apply law (reference arm).

Mirrors Rust's ``jas_dioxus/src/interpreter/boolean_host.rs`` and
``Controller::apply_destructive_boolean`` /
``apply_destructive_boolean_minting`` in
``jas_dioxus/src/document/controller.rs``.

Covers the five ``BooleanOptions`` keys that the nine shared cases in
``test_fixtures/actions/boolean.json`` leave at their defaults, plus option
parsing, guards, container operands, stroke-profile preservation, merge
grouping, and single-transaction undo with post-op simplify.
"""

from __future__ import annotations

import json
import math
import pathlib

import pytest

from workspace_interpreter.boolean_law import (
    BOOLEAN_KEYS,
    COMPOUND_BOOLEAN_OPS,
    DEFAULT_PRECISION,
    DEFAULT_SIMPLIFY_PRECISION,
    DESTRUCTIVE_BOOLEAN_OPS,
    BooleanOptions,
    apply_destructive_boolean,
    collapse_collinear_points,
    compound_operation,
    destructive_op_name,
    expand_compound_shape,
    make_compound_shape,
    release_compound_shape,
    run_boolean,
    run_destructive_boolean,
)
from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

_op_layer_on_path()

from document.controller import element_ids
from document.document import Document, ElementSelection, Selection
from document.model import Model
from geometry.element import (
    BlendMode,
    ClosePath,
    Color,
    CompoundOperation,
    CompoundShape,
    Ellipse,
    Fill,
    FillRule,
    Group,
    Layer,
    Line,
    LineTo,
    LiveElement,
    Mask,
    MoveTo,
    Path,
    Polygon,
    Rect,
    Stroke,
    StrokeWidthPoint,
    Transform,
    Visibility,
)
from geometry.test_json import document_to_test_json

ROOT = pathlib.Path(__file__).resolve().parents[2]
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))

RED = Fill(color=Color.rgb(1.0, 0.0, 0.0))
BLUE = Fill(color=Color.rgb(0.0, 0.0, 1.0))
BLACK_STROKE = Stroke(color=Color.rgb(0.0, 0.0, 0.0), width=1.0)


def _store_with(children, selected_indices, state_overrides=None) -> StateStore:
    doc = Document(
        layers=(Layer(name="Layer 1", children=tuple(children)),),
        selected_layer=0,
        selection=Selection.of(
            [ElementSelection.all((0, i)) for i in selected_indices]
        ),
    )
    defaults = state_defaults(W["state"])
    store = StateStore(
        defaults=defaults,
        document=json.loads(document_to_test_json(doc)),
    )
    if state_overrides:
        for k, v in state_overrides.items():
            store.set(k, v)
    return store


def _dispatch_action(store: StateStore, action_name: str) -> None:
    spec = W["actions"][action_name]
    diagnostics: list = []
    run_effects(
        list(spec["effects"]),
        {"param": {}},
        store,
        actions=W["actions"],
        dialogs=W["dialogs"],
        diagnostics=diagnostics,
    )
    assert not [d for d in diagnostics if d.get("reason") == "unknown_effect"], diagnostics
    store._held_model().commit_txn()


# ---------------------------------------------------------------------------
# The five BooleanOptions keys left at their defaults by actions/boolean.json
# ---------------------------------------------------------------------------


def test_option_boolean_precision_controls_arc_flattening_segment_count():
    """``boolean_precision`` (default 0.0283).

    Derived from Rust:
    - ``jas_dioxus/src/interpreter/boolean_host.rs:83`` reads
      ``boolean_precision`` into ``BooleanOptions.precision``.
    - ``jas_dioxus/src/document/controller.rs:2508,2514`` passes
      ``options.precision`` to ``element_to_polygon_set``.
    - ``jas_dioxus/src/geometry/live.rs:1339-1351,1438-1464``: ``Rect`` emits
      4 exact corners independent of ``precision``, so two overlapping rects
      cannot show ``boolean_precision``. An ``Ellipse`` of radius ``r``
      flattens to ``max(ceil(pi * sqrt(r / (2 * precision))), 8)`` vertices.

    Smallest shape that shows it: an ``Ellipse(cx=50, cy=50, rx=50, ry=50)``
    unioned with an interior ``Rect(40, 40, 20, 20)`` (strictly inside even
    the 8-gon, apothem ``50 * cos(pi/8) > 10 * sqrt(2)``), so the union is
    the flattened circle itself with exact vertex count ``segments_for_arc``.
    """
    radius = 50.0
    shapes = [
        Ellipse(cx=50.0, cy=50.0, rx=radius, ry=radius, fill=RED),
        Rect(x=40.0, y=40.0, width=20.0, height=20.0, fill=BLUE),
    ]
    for precision in (DEFAULT_PRECISION, 1.0, 10.0):
        expected_n = max(math.ceil(math.pi * math.sqrt(radius / (2.0 * precision))), 8)
        store = _store_with(shapes, [0, 1], {"boolean_precision": precision})
        _dispatch_action(store, "boolean_union")
        children = store._document["layers"][0]["children"]
        assert len(children) == 1
        assert children[0]["type"] == "polygon"
        assert len(children[0]["points"]) == expected_n


def test_option_boolean_remove_redundant_points_collapses_collinear_vertices():
    """``boolean_remove_redundant_points`` (default False).

    Derived from Rust:
    - ``jas_dioxus/src/interpreter/boolean_host.rs:84`` reads
      ``boolean_remove_redundant_points``.
    - ``jas_dioxus/src/document/controller.rs:2912-2916`` runs
      ``collapse_collinear_points(ring, options.precision)`` when true.
    - ``jas_dioxus/src/document/controller.rs:276-308`` drops every ring
      vertex whose perpendicular distance to ``prev -> next`` is ``< tol``.
    - ``jas_dioxus/src/document/controller.rs:6442``
      (``destructive_remove_redundant_points_collapses_collinear``) pins the
      same 8 off / 4 on counts on the same two rects.

    Two diagonally overlapping rects (as in ``overlapping_rects.svg``) have
    only 90-degree corners, so redundant-point removal changes nothing there.
    Two horizontally aligned overlapping rects ``Rect(0,0,10,10)`` and
    ``Rect(5,0,10,10)`` share collinear top (``y=0``) and bottom (``y=10``)
    edges split at ``x=5`` and ``x=10`` by the sweep, leaving 8 vertices when
    ``false`` and collapsing to the 4 outer corners when ``true``.
    """
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=0.0, width=10.0, height=10.0, fill=BLUE),
    ]

    store_off = _store_with(shapes, [0, 1], {"boolean_remove_redundant_points": False})
    _dispatch_action(store_off, "boolean_union")
    pts_off = store_off._document["layers"][0]["children"][0]["points"]
    assert len(pts_off) == 8

    store_on = _store_with(shapes, [0, 1], {"boolean_remove_redundant_points": True})
    _dispatch_action(store_on, "boolean_union")
    pts_on = store_on._document["layers"][0]["children"][0]["points"]
    assert len(pts_on) == 4
    assert {tuple(p) for p in pts_on} == {
        (0.0, 0.0),
        (15.0, 0.0),
        (15.0, 10.0),
        (0.0, 10.0),
    }

    # Threshold check from controller.rs:294-299: a vertex offset by 0.2 pt
    # survives when tol=0.1 (0.2 >= 0.1) and drops when tol=0.5 (0.2 < 0.5).
    bumped = [(0.0, 0.0), (5.0, 0.2), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    assert len(collapse_collinear_points(bumped, 0.1)) == 5
    assert len(collapse_collinear_points(bumped, 0.5)) == 4


def test_option_boolean_remove_redundant_points_collapses_within_boolean_precision():
    """``boolean_remove_redundant_points`` collapses using ``boolean_precision``.

    Derived from Rust:
    - ``jas_dioxus/src/document/controller.rs:2912-2916`` calls
      ``collapse_collinear_points(ring, options.precision)`` when
      ``options.remove_redundant_points`` is true, so the collapse tolerance
      IS the ``boolean_precision`` option.

    Both sides are pinned so that a tolerance read from anywhere other than
    ``options.precision`` fails one of them: at the default precision
    (0.0283) the 0.2 pt bump survives, while at ``boolean_precision=0.5``
    it collapses to the four outer corners.
    """
    shapes = [
        Polygon(
            points=(
                (0.0, 0.0),
                (5.0, 0.2),
                (10.0, 0.0),
                (10.0, 10.0),
                (0.0, 10.0),
            ),
            fill=RED,
        ),
        Rect(x=0.0, y=5.0, width=10.0, height=10.0, fill=RED),
    ]

    store_default = _store_with(
        shapes, [0, 1], {"boolean_remove_redundant_points": True}
    )
    _dispatch_action(store_default, "boolean_union")
    children_default = store_default._document["layers"][0]["children"]
    assert len(children_default) == 1
    pts_default = {tuple(p) for p in children_default[0]["points"]}
    assert (5.0, 0.2) in pts_default

    store_loose = _store_with(
        shapes,
        [0, 1],
        {"boolean_remove_redundant_points": True, "boolean_precision": 0.5},
    )
    _dispatch_action(store_loose, "boolean_union")
    children_loose = store_loose._document["layers"][0]["children"]
    assert len(children_loose) == 1
    pts_loose = {tuple(p) for p in children_loose[0]["points"]}
    assert (5.0, 0.2) not in pts_loose
    assert pts_loose == {(0.0, 0.0), (10.0, 0.0), (10.0, 15.0), (0.0, 15.0)}


def test_option_boolean_divide_remove_unpainted_drops_unpainted_divide_fragments():
    """``boolean_divide_remove_unpainted`` (default False).

    Derived from Rust:
    - ``jas_dioxus/src/interpreter/boolean_host.rs:85`` reads
      ``boolean_divide_remove_unpainted``.
    - ``jas_dioxus/src/document/controller.rs:2902-2908`` skips an output
      fragment iff ``op_name == "divide" && options.divide_remove_unpainted
      && fill.is_none() && stroke.is_none()``.

    Both rects in ``overlapping_rects.svg`` carry solid fills, so this option
    changes nothing on them. Smallest input that shows it: an unpainted back
    rect ``(fill=None, stroke=None)`` overlapping a filled front rect —
    ``divide`` emits 3 fragments when ``false`` (including the unpainted
    back-only piece) and 2 painted fragments when ``true``. Non-divide ops
    keep an unpainted survivor even when the flag is ``true``.
    """
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=None, stroke=None),
        Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=BLUE, stroke=None),
    ]

    store_keep = _store_with(shapes, [0, 1], {"boolean_divide_remove_unpainted": False})
    _dispatch_action(store_keep, "boolean_divide")
    children_keep = store_keep._document["layers"][0]["children"]
    assert len(children_keep) == 3
    assert sum(1 for c in children_keep if c["fill"] is None and c["stroke"] is None) == 1

    store_drop = _store_with(shapes, [0, 1], {"boolean_divide_remove_unpainted": True})
    _dispatch_action(store_drop, "boolean_divide")
    children_drop = store_drop._document["layers"][0]["children"]
    assert len(children_drop) == 2
    assert all(c["fill"] is not None for c in children_drop)

    # Non-divide arm ignores divide_remove_unpainted (controller.rs:2902).
    store_sub = _store_with(shapes, [0, 1], {"boolean_divide_remove_unpainted": True})
    _dispatch_action(store_sub, "boolean_subtract_front")
    children_sub = store_sub._document["layers"][0]["children"]
    assert len(children_sub) == 1
    assert children_sub[0]["fill"] is None and children_sub[0]["stroke"] is None


def test_option_boolean_apply_simplify_after_op_refits_output_in_one_undo_step():
    """``boolean_apply_simplify_after_op`` (default False).

    Derived from Rust:
    - ``jas_dioxus/src/interpreter/boolean_host.rs:86,99-101`` calls
      ``Controller::simplify_selection(model, options.simplify_precision)``
      right after ``apply_destructive_boolean`` when true.
    - ``jas_dioxus/src/document/controller.rs:3138-3154`` replaces each
      selected ``Polygon`` with a ``Path`` carrying ``simplify_polyline``
      commands and ``FillRule::NonZero``.
    - ``jas_dioxus/src/interpreter/boolean_host.rs:11-14``: both steps join
      the action's single ``snapshot`` transaction, so one undo restores the
      original two operands.

    Two overlapping rects already show it: ``boolean_union`` emits a
    ``Polygon`` when ``false``, and a ``Path`` (``M`` + 8 ``L`` + ``Z``,
    since every corner of the L-union is 90 degrees > 30-degree corner
    threshold) when ``true``.
    """
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=BLUE),
    ]

    store_off = _store_with(shapes, [0, 1], {"boolean_apply_simplify_after_op": False})
    _dispatch_action(store_off, "boolean_union")
    c_off = store_off._document["layers"][0]["children"]
    assert len(c_off) == 1
    assert c_off[0]["type"] == "polygon"

    store_on = _store_with(shapes, [0, 1], {"boolean_apply_simplify_after_op": True})
    _dispatch_action(store_on, "boolean_union")
    c_on = store_on._document["layers"][0]["children"]
    assert len(c_on) == 1
    assert c_on[0]["type"] == "path"
    cmds = [cmd["cmd"] for cmd in c_on[0]["d"]]
    assert cmds == ["M", "L", "L", "L", "L", "L", "L", "L", "L", "Z"]
    assert "fill_rule" not in c_on[0]  # FillRule.NONZERO is omitted in test JSON

    # Single undo restores both original rects (boolean + simplify in one txn).
    model = store_on._held_model()
    assert model.can_undo
    model.undo()
    assert len(model.document.layers[0].children) == 2
    assert all(isinstance(e, Rect) for e in model.document.layers[0].children)
    assert not model.can_undo


def test_option_boolean_simplify_precision_controls_curve_fit_segment_count():
    """``boolean_simplify_precision`` (default 0.5).

    Derived from Rust:
    - ``jas_dioxus/src/interpreter/boolean_host.rs:87,100`` passes
      ``boolean_simplify_precision`` to ``Controller::simplify_selection``.
    - ``jas_dioxus/src/document/controller.rs:3139`` calls
      ``simplify_polyline(&p.points, precision, true)``, which detects
      corners > 30 degrees and only calls Schneider ``fit_curve(run,
      precision)`` on runs of >= 3 points.

    Two overlapping rects have only 90-degree corners (every run has 2
    points, emitting ``LineTo`` without calling ``fit_curve``), so
    ``boolean_simplify_precision`` changes nothing on two overlapping rects.
    Smallest shape that shows it: ``Ellipse(50, 50, 50, 50)`` unioned with
    interior ``Rect(40, 40, 20, 20)`` at default ``boolean_precision=0.0283``
    (94 vertices, ~3.83-degree turn per vertex < 30 degrees, so one smooth
    run enters ``fit_curve``) with ``boolean_apply_simplify_after_op=True``.
    Tighter ``boolean_simplify_precision`` (0.001) forces ``fit_curve`` to
    subdivide into strictly more ``CurveTo`` segments than loose (10.0).
    """
    shapes = [
        Ellipse(cx=50.0, cy=50.0, rx=50.0, ry=50.0, fill=RED),
        Rect(x=40.0, y=40.0, width=20.0, height=20.0, fill=BLUE),
    ]

    store_tight = _store_with(
        shapes,
        [0, 1],
        {
            "boolean_apply_simplify_after_op": True,
            "boolean_simplify_precision": 0.001,
        },
    )
    _dispatch_action(store_tight, "boolean_union")
    d_tight = store_tight._document["layers"][0]["children"][0]["d"]
    curves_tight = [c for c in d_tight if c["cmd"] == "C"]

    store_loose = _store_with(
        shapes,
        [0, 1],
        {
            "boolean_apply_simplify_after_op": True,
            "boolean_simplify_precision": 10.0,
        },
    )
    _dispatch_action(store_loose, "boolean_union")
    d_loose = store_loose._document["layers"][0]["children"][0]["d"]
    curves_loose = [c for c in d_loose if c["cmd"] == "C"]

    assert len(curves_loose) >= 1
    assert len(curves_tight) > len(curves_loose)


# ---------------------------------------------------------------------------
# Key classification, option parsing, guards, and preservation laws
# ---------------------------------------------------------------------------


def test_options_from_store_defaults_and_fallbacks():
    """Mirrors ``jas_dioxus/src/interpreter/boolean_host.rs:190-202``."""
    empty = StateStore()
    assert BooleanOptions.from_store(empty) == BooleanOptions(
        precision=DEFAULT_PRECISION,
        remove_redundant_points=False,
        divide_remove_unpainted=False,
        apply_simplify_after_op=False,
        simplify_precision=DEFAULT_SIMPLIFY_PRECISION,
    )

    s = StateStore()
    s.set("boolean_precision", 0.5)
    s.set("boolean_remove_redundant_points", True)
    s.set("boolean_divide_remove_unpainted", True)
    s.set("boolean_apply_simplify_after_op", True)
    s.set("boolean_simplify_precision", 2)
    assert BooleanOptions.from_store(s) == BooleanOptions(
        precision=0.5,
        remove_redundant_points=True,
        divide_remove_unpainted=True,
        apply_simplify_after_op=True,
        simplify_precision=2.0,
    )

    # Mistyped values (bool for number, string for bool) fall back to defaults.
    bad = StateStore()
    bad.set("boolean_precision", True)
    bad.set("boolean_remove_redundant_points", "yes")
    bad.set("boolean_simplify_precision", "bad")
    assert BooleanOptions.from_store(bad) == BooleanOptions()


def test_destructive_key_classification():
    """Mirrors ``jas_dioxus/src/interpreter/boolean_host.rs:168-187``."""
    assert len(DESTRUCTIVE_BOOLEAN_OPS) == 9
    for key in DESTRUCTIVE_BOOLEAN_OPS:
        assert destructive_op_name(key) == key.removeprefix("boolean_")
    for rejected in (
        "boolean_union_compound",
        "boolean_subtract_front_compound",
        "boolean_intersection_compound",
        "boolean_exclude_compound",
        "expand_compound_shape",
        "make_compound_shape",
        "release_compound_shape",
        "repeat_boolean_operation",
        "boolean_nope",
    ):
        assert destructive_op_name(rejected) is None


def test_guards_noop_on_fewer_than_two_non_siblings_unknown_and_no_doc():
    """Mirrors ``jas_dioxus/src/document/controller.rs:2470-2493``."""
    # Single selected element -> no-op.
    store_one = _store_with([Rect(0.0, 0.0, 10.0, 10.0, fill=RED)], [0])
    before = json.dumps(store_one._document, sort_keys=True)
    _dispatch_action(store_one, "boolean_union")
    assert json.dumps(store_one._document, sort_keys=True) == before

    # Non-siblings (different layers) -> no-op.
    doc = Document(
        layers=(
            Layer(name="L1", children=(Rect(0.0, 0.0, 10.0, 10.0, fill=RED),)),
            Layer(name="L2", children=(Rect(5.0, 5.0, 10.0, 10.0, fill=BLUE),)),
        ),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((1, 0)),
        ]),
    )
    model = Model(document=doc)
    apply_destructive_boolean(model, "union")
    assert model.document is doc

    # Unknown op -> declined, changes nothing.
    assert not run_destructive_boolean(model, "boolean_nope")

    # Document-less store -> no-op without unknown_effect warning.
    docless = StateStore(defaults=state_defaults(W["state"]))
    diags: list = []
    run_effects([{"boolean_union": True}], {}, docless, diagnostics=diags)
    assert diags == []


def test_survivor_stroke_profile_emits_path_instead_of_demoting_to_polygon():
    """Mirrors ``jas_dioxus/src/document/controller.rs:2929-2955``:
    a 1 -> 1 survivor carrying a stroke profile (width_points / stroke_brush /
    stroke_brush_overrides) emits ``Path`` with ``FillRule.EVENODD`` so the
    profile is not lost by demotion to ``Polygon``."""
    wp = (StrokeWidthPoint(t=0.5, width_left=3.0, width_right=3.0),)
    survivor = Path(
        d=(
            MoveTo(0.0, 0.0),
            LineTo(10.0, 0.0),
            LineTo(10.0, 10.0),
            LineTo(0.0, 10.0),
            ClosePath(),
        ),
        fill=RED,
        stroke=BLACK_STROKE,
        width_points=wp,
        stroke_brush="default/chalk",
        stroke_brush_overrides='{"scale":1.5}',
        id="surv0001",
    )
    cutter = Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=BLUE)
    doc = Document(
        layers=(Layer(name="L1", children=(survivor, cutter)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    apply_destructive_boolean(model, "subtract_front")
    out = model.document.layers[0].children
    assert len(out) == 1
    assert isinstance(out[0], Path)
    assert out[0].id == "surv0001"
    assert out[0].width_points == wp
    assert out[0].stroke_brush == "default/chalk"
    assert out[0].stroke_brush_overrides == '{"scale":1.5}'
    assert out[0].fill_rule is FillRule.EVENODD


def test_union_merges_common_and_mints_id_only_when_at_stake():
    """Mirrors ``jas_dioxus/src/document/controller.rs:2551-2595``:
    asserting-sources unanimity for ``name``, composed opacity for a container
    front operand, and lazy ID minting (only when some source carries an ID)."""
    r1 = Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED, name="hull", id="orig0001")
    r2 = Group(
        children=(
            Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=BLUE, opacity=0.8),
        ),
        opacity=0.5,
        blend_mode=BlendMode.MULTIPLY,
    )
    doc = Document(
        layers=(Layer(name="L1", children=(r1, r2)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    minted = iter(["fresh001"])
    apply_destructive_boolean(model, "union", mint=lambda: next(minted))
    out = model.document.layers[0].children
    assert len(out) == 1
    assert isinstance(out[0], Polygon)
    assert out[0].id == "fresh001"
    assert out[0].name == "hull"
    assert out[0].fill == BLUE
    assert math.isclose(out[0].opacity, 0.4)
    assert out[0].blend_mode is BlendMode.MULTIPLY


def test_merge_unions_same_solid_fill_and_keeps_none_fills_separate():
    """Mirrors ``jas_dioxus/src/document/controller.rs:61-66,2812-2873``:
    MERGE unions trimmed survivors with equal solid fills into one element,
    and never merges ``None`` fills."""
    # Two same-color overlapping rects merge into 1 polygon.
    same = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=RED),
    ]
    store_same = _store_with(same, [0, 1])
    _dispatch_action(store_same, "boolean_merge")
    assert len(store_same._document["layers"][0]["children"]) == 1

    # Two None-fill overlapping rects stay 2 polygons (controller.rs:61-66).
    unfilled = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=None, stroke=BLACK_STROKE),
        Rect(x=5.0, y=5.0, width=10.0, height=10.0, fill=None, stroke=BLACK_STROKE),
    ]
    store_none = _store_with(unfilled, [0, 1])
    _dispatch_action(store_none, "boolean_merge")
    assert len(store_none._document["layers"][0]["children"]) == 2


def test_group_operand_unions_overlapping_children():
    """Mirrors ``jas_dioxus/src/geometry/live.rs:1404-1415`` (``union_of_members``):
    overlapping children inside a ``Group`` operand union rather than cancel
    under even-odd."""
    grp = Group(
        children=(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
            Rect(x=5.0, y=0.0, width=10.0, height=10.0, fill=RED),
        ),
    )
    cutter = Rect(x=20.0, y=0.0, width=5.0, height=5.0, fill=BLUE)
    doc = Document(
        layers=(Layer(name="L1", children=(grp, cutter)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    apply_destructive_boolean(model, "subtract_front")
    out = model.document.layers[0].children
    assert len(out) == 1
    # Union of [0,10]x[0,10] and [5,15]x[0,10] is a single solid [0,15]x[0,10]
    # region (1 ring, Polygon), NOT two rings with a cancelled hole [5,10].
    assert isinstance(out[0], Polygon)
    xs = [p[0] for p in out[0].points]
    ys = [p[1] for p in out[0].points]
    assert (min(xs), max(xs), min(ys), max(ys)) == (0.0, 15.0, 0.0, 10.0)


# ---------------------------------------------------------------------------
# Compound shapes: Make, Release, Expand, and Repeat (G77)
# Mirrors jas_dioxus/src/interpreter/boolean_host.rs,
# jas_dioxus/src/document/controller.rs, and jas_dioxus/src/panel_behavior.rs.
# ---------------------------------------------------------------------------

GREEN_COLOR = Color.rgb(0.0, 1.0, 0.0)


def _a_mask() -> Mask:
    return Mask(
        subtree=Rect(
            x=0.0,
            y=0.0,
            width=4.0,
            height=4.0,
            rx=0.0,
            ry=0.0,
            fill=Fill(color=Color.BLACK),
            stroke=None,
        ),
        clip=False,
        invert=False,
        disabled=False,
        linked=True,
        unlink_transform=None,
    )


def _setup_model() -> Model:
    rect = Rect(x=0.0, y=0.0, width=10.0, height=10.0)
    group = Group(
        children=(
            Line(x1=1.0, y1=1.0, x2=2.0, y2=2.0),
            Line(x1=3.0, y1=3.0, x2=4.0, y2=4.0),
        )
    )
    line = Line(x1=0.0, y1=0.0, x2=5.0, y2=5.0)
    layer = Layer(name="L0", children=(rect, group, line))
    return Model(document=Document(layers=(layer,), selected_layer=0))


def _two_overlapping_rects() -> Model:
    r1 = Rect(x=0.0, y=0.0, width=10.0, height=10.0)
    r2 = Rect(x=5.0, y=0.0, width=10.0, height=10.0)
    layer = Layer(name="L0", children=(r1, r2))
    doc = Document(
        layers=(layer,),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    return Model(document=doc)


def _rich_rect(
    x: float,
    w: float,
    elem_id: str,
    name: str | None,
    opacity: float,
    transform: Transform | None = None,
) -> Rect:
    r = Rect(
        x=x,
        y=0.0,
        width=w,
        height=10.0,
        rx=0.0,
        ry=0.0,
        fill=Fill(color=Color.BLACK),
        stroke=Stroke(color=Color.BLACK, width=2.0),
        opacity=opacity,
        blend_mode=BlendMode.MULTIPLY,
        transform=transform,
        locked=False,
        visibility=Visibility.OUTLINE,
        mask=_a_mask(),
        name=name,
        id=elem_id,
    )
    assert r.opacity != 1.0
    assert r.blend_mode is not BlendMode.NORMAL
    assert r.visibility is not Visibility.PREVIEW
    assert r.mask is not None
    assert r.id is not None
    return r


def _rich_pair(
    back_name: str | None,
    front_name: str | None,
    back_opacity: float,
    front_opacity: float,
    back_transform: Transform | None = None,
    front_transform: Transform | None = None,
) -> Model:
    back = _rich_rect(0.0, 10.0, "id-back", back_name, back_opacity, back_transform)
    front = _rich_rect(5.0, 10.0, "id-front", front_name, front_opacity, front_transform)
    layer = Layer(name="L0", children=(back, front))
    doc = Document(
        layers=(layer,),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    return Model(document=doc)


def _rich_compound(op: CompoundOperation) -> Model:
    back = _rich_rect(0.0, 10.0, "op-back", "port", 0.5)
    front = _rich_rect(5.0, 10.0, "op-front", "starboard", 0.5)
    cs = CompoundShape(
        operation=op,
        operands=(back, front),
        fill=Fill(color=Color.BLACK),
        stroke=Stroke(color=Color.BLACK, width=2.0),
        opacity=0.25,
        blend_mode=BlendMode.MULTIPLY,
        transform=None,
        locked=False,
        visibility=Visibility.OUTLINE,
        mask=_a_mask(),
        id="cs-1",
    )
    assert cs.opacity != 1.0
    assert cs.blend_mode is not BlendMode.NORMAL
    assert cs.visibility is not Visibility.PREVIEW
    assert cs.mask is not None
    assert cs.id is not None
    layer = Layer(name="L0", children=(cs,))
    doc = Document(
        layers=(layer,),
        selected_layer=0,
        selection=Selection.of([ElementSelection.all((0, 0))]),
    )
    return Model(document=doc)


def _only_child(model: Model):
    children = model.document.layers[0].children
    assert len(children) == 1, f"expected exactly one output element, got {len(children)}"
    return children[0]


def _polygon_point_bbox(elem) -> tuple[float, float, float, float]:
    assert isinstance(elem, Polygon), f"expected Polygon, got {elem!r}"
    xs = [p[0] for p in elem.points]
    ys = [p[1] for p in elem.points]
    min_x, max_x = min(xs), max(xs)
    min_y, max_y = min(ys), max(ys)
    return (min_x, min_y, max_x - min_x, max_y - min_y)


def _children_by_left_edge(model: Model) -> list:
    return sorted(
        model.document.layers[0].children,
        key=lambda e: _polygon_point_bbox(e)[0],
    )


def _collect_all_ids(doc: Document) -> list[str]:
    seen: list[str] = []

    def walk(elem) -> None:
        if getattr(elem, "id", None) is not None:
            seen.append(elem.id)
        if isinstance(elem, CompoundShape):
            for o in elem.operands:
                walk(o)
        for c in getattr(elem, "children", None) or ():
            walk(c)

    for layer in doc.layers:
        walk(layer)
    return seen


def _assert_ids_unique(model: Model, label: str) -> None:
    seen = _collect_all_ids(model.document)
    assert len(set(seen)) == len(seen), f"duplicate id after {label}: {seen!r}"


def test_the_fourteen_keys_are_classified_and_nothing_else_is():
    """Mirrors ``jas_dioxus/src/interpreter/boolean_host.rs:168-187``."""
    destructive = (
        "union",
        "subtract_front",
        "intersection",
        "exclude",
        "divide",
        "trim",
        "merge",
        "crop",
        "subtract_back",
    )
    compound = (
        ("union", CompoundOperation.UNION),
        ("subtract_front", CompoundOperation.SUBTRACT_FRONT),
        ("intersection", CompoundOperation.INTERSECTION),
        ("exclude", CompoundOperation.EXCLUDE),
    )
    for op in destructive:
        assert destructive_op_name(f"boolean_{op}") == op
        assert compound_operation(f"boolean_{op}") is None
    for op, expected in compound:
        assert compound_operation(f"boolean_{op}_compound") is expected
        assert destructive_op_name(f"boolean_{op}_compound") is None
    assert "expand_compound_shape" in BOOLEAN_KEYS
    assert destructive_op_name("expand_compound_shape") is None
    assert compound_operation("expand_compound_shape") is None
    assert len(COMPOUND_BOOLEAN_OPS) == 4
    assert len(BOOLEAN_KEYS) == 14
    assert all(
        destructive_op_name(k) is not None
        or compound_operation(k) is not None
        or k == "expand_compound_shape"
        for k in BOOLEAN_KEYS
    )
    model = _two_overlapping_rects()
    for no in (
        "boolean_divide_compound",
        "boolean_",
        "make_compound_shape",
        "repeat_boolean_operation",
        "boolean_union_x",
    ):
        assert no not in BOOLEAN_KEYS, no
        assert destructive_op_name(no) is None, no
        assert compound_operation(no) is None, no
        assert not run_boolean(model, no), no


def test_a_compound_key_makes_a_live_shape_and_expand_removes_it():
    """Mirrors ``jas_dioxus/src/interpreter/boolean_host.rs:227-233``."""
    r1 = Rect(x=0.0, y=0.0, width=10.0, height=10.0)
    r2 = Rect(x=5.0, y=5.0, width=10.0, height=10.0)
    doc = Document(
        layers=(Layer(name="L0", children=(r1, r2)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    assert run_boolean(model, "boolean_union_compound")
    assert any(isinstance(e, LiveElement) for e in model.document.layers[0].children), (
        "no compound made"
    )
    assert run_boolean(model, "expand_compound_shape")
    assert not any(
        isinstance(e, LiveElement) for e in model.document.layers[0].children
    ), "not expanded"


def test_make_compound_shape_wraps_selection_in_one_live_element():
    """Mirrors ``jas_dioxus/src/document/controller.rs:5827-5844``, plus
    pinning that the compound sits in the FIRST operand's slot."""
    import dataclasses

    model = _setup_model()
    model.edit_document(
        dataclasses.replace(
            model.document,
            selection=Selection.of([
                ElementSelection.all((0, 0)),
                ElementSelection.all((0, 2)),
            ]),
        )
    )
    make_compound_shape(model)
    children = model.document.layers[0].children
    assert len(children) == 2
    assert sum(1 for c in children if isinstance(c, LiveElement)) == 1
    assert isinstance(children[0], CompoundShape), (
        "compound must sit in the first operand's slot"
    )
    assert len(model.document.selection) == 1
    assert model.document.selection[0].path == (0, 0)


def test_make_compound_shape_with_op_subtract_front():
    """Mirrors ``jas_dioxus/src/document/controller.rs:5847-5859``."""
    model = _two_overlapping_rects()
    make_compound_shape(model, CompoundOperation.SUBTRACT_FRONT)
    child = model.document.layers[0].children[0]
    assert isinstance(child, CompoundShape)
    assert child.operation is CompoundOperation.SUBTRACT_FRONT


def test_make_compound_shape_with_op_intersection():
    """Mirrors ``jas_dioxus/src/document/controller.rs:5862-5874``."""
    model = _two_overlapping_rects()
    make_compound_shape(model, CompoundOperation.INTERSECTION)
    child = model.document.layers[0].children[0]
    assert isinstance(child, CompoundShape)
    assert child.operation is CompoundOperation.INTERSECTION


def test_make_compound_shape_with_op_exclude():
    """Mirrors ``jas_dioxus/src/document/controller.rs:5877-5889``."""
    model = _two_overlapping_rects()
    make_compound_shape(model, CompoundOperation.EXCLUDE)
    child = model.document.layers[0].children[0]
    assert isinstance(child, CompoundShape)
    assert child.operation is CompoundOperation.EXCLUDE


def test_make_compound_shape_menu_still_uses_union():
    """Mirrors ``jas_dioxus/src/document/controller.rs:5892-5903``."""
    model = _two_overlapping_rects()
    make_compound_shape(model)
    child = model.document.layers[0].children[0]
    assert isinstance(child, CompoundShape)
    assert child.operation is CompoundOperation.UNION


def test_release_compound_shape_restores_operands():
    """Mirrors ``jas_dioxus/src/document/controller.rs:6061-6077``."""
    import dataclasses

    model = _setup_model()
    model.edit_document(
        dataclasses.replace(
            model.document,
            selection=Selection.of([
                ElementSelection.all((0, 0)),
                ElementSelection.all((0, 2)),
            ]),
        )
    )
    make_compound_shape(model)
    release_compound_shape(model)
    children = model.document.layers[0].children
    assert sum(1 for c in children if isinstance(c, LiveElement)) == 0
    assert len(children) == 3
    assert len(model.document.selection) == 2


def test_make_compound_shape_over_a_grouped_operand_takes_its_members_paint():
    """Mirrors ``jas_dioxus/src/document/controller.rs:6717-6729``."""
    back = Group(
        name="wrapper",
        children=(
            Rect(
                x=0.0,
                y=0.0,
                width=10.0,
                height=10.0,
                fill=RED,
                stroke=Stroke(color=GREEN_COLOR, width=3.0),
            ),
        ),
    )
    front = Group(
        name="wrapper",
        children=(
            Rect(
                x=5.0,
                y=0.0,
                width=10.0,
                height=10.0,
                fill=BLUE,
                stroke=Stroke(color=Color.BLACK, width=7.0),
            ),
        ),
    )
    doc = Document(
        layers=(Layer(name="L0", children=(back, front)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    make_compound_shape(model)
    child = model.document.layers[0].children[0]
    assert child.fill is not None and child.fill.color == BLUE.color
    assert child.stroke is not None and child.stroke.width == 7.0


def test_make_compound_shape_over_a_grouped_operand_composes_the_opacities():
    """Mirrors ``jas_dioxus/src/document/controller.rs:6887-6902``."""
    container_opacity = 0.5
    leaf_opacity = 0.8
    back = Rect(
        x=0.0,
        y=0.0,
        width=10.0,
        height=10.0,
        fill=BLUE,
        stroke=Stroke(color=Color.BLACK, width=7.0),
        opacity=1.0,
    )
    front = Group(
        opacity=container_opacity,
        children=(
            Rect(
                x=5.0,
                y=0.0,
                width=10.0,
                height=10.0,
                fill=BLUE,
                stroke=Stroke(color=Color.BLACK, width=7.0),
                opacity=leaf_opacity,
            ),
        ),
    )
    doc = Document(
        layers=(Layer(name="L0", children=(back, front)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    make_compound_shape(model)
    child = model.document.layers[0].children[0]
    assert child.opacity == container_opacity * leaf_opacity


def test_expand_compound_shape_replaces_with_polygons():
    """Mirrors ``jas_dioxus/src/document/controller.rs:6999-7027``."""
    model = _two_overlapping_rects()
    make_compound_shape(model)
    expand_compound_shape(model)
    children = model.document.layers[0].children
    assert len(children) == 1
    assert isinstance(children[0], Polygon)
    assert len(model.document.selection) == 1


def test_compound_shape_make_never_wears_an_operand_s_id():
    """Mirrors ``jas_dioxus/src/document/controller.rs:9731-9745``."""
    model = _rich_pair("hull", "keel", 0.25, 0.75)
    make_compound_shape(model, CompoundOperation.UNION)
    out = _only_child(model)
    bx, by, bw, bh = out.bounds()
    assert (
        abs(bx - 0.0) < 1e-9
        and abs(by - 0.0) < 1e-9
        and abs(bw - 15.0) < 1e-9
        and abs(bh - 10.0) < 1e-9
    ), f"compound bbox should be [0..15]x[0..10], got {bx},{by},{bw},{bh}"
    assert out.id != "id-front"
    assert out.id != "id-back"


def test_compound_shape_make_leaves_no_duplicate_id_in_the_document():
    """Mirrors ``jas_dioxus/src/document/controller.rs:9750-9778``."""
    model = _rich_pair("hull", "keel", 0.25, 0.75)
    make_compound_shape(model, CompoundOperation.UNION)
    _assert_ids_unique(model, "Make Compound Shape")


def test_compound_shape_make_leaves_its_operands_untouched():
    """Mirrors ``jas_dioxus/src/document/controller.rs:9782-9797``."""
    model = _rich_pair("hull", "keel", 0.25, 0.75)
    make_compound_shape(model, CompoundOperation.UNION)
    out = _only_child(model)
    assert isinstance(out, CompoundShape)
    assert len(out.operands) == 2
    assert out.operands[0].id == "id-back"
    assert out.operands[1].id == "id-front"
    assert out.operands[0].name == "hull"
    assert out.operands[1].name == "keel"


def test_compound_shape_make_takes_paint_but_not_identity_or_mask():
    """Mirrors ``jas_dioxus/src/document/controller.rs:9803-9821``."""
    model = _rich_pair("hull", "keel", 0.25, 0.75)
    make_compound_shape(model, CompoundOperation.UNION)
    out = _only_child(model)
    assert out.opacity == 0.75
    assert out.blend_mode is BlendMode.MULTIPLY
    assert out.fill is not None
    assert out.stroke is not None
    assert out.id is None
    assert out.mask is None
    assert getattr(out, "name", None) is None
    assert getattr(out, "tool_origin", None) is None


def test_compound_shape_make_wears_no_transform_and_keeps_the_operands_own():
    """Mirrors Rust's ``compound_shape_make_wears_no_transform_...``: a wrapper
    is new and wears no member's, whether the operands agree or not."""
    t = Transform.translate(12.0, 34.0)
    for back in (t, None):
        model = _rich_pair(
            None, None, 0.5, 0.5, back_transform=back, front_transform=t)
        make_compound_shape(model, CompoundOperation.UNION)
        out = _only_child(model)
        assert out.transform is None
        assert [op.transform for op in out.operands] == [back, t]


def test_expand_compound_shape_leaves_no_duplicate_id_in_the_document():
    """Mirrors ``jas_dioxus/src/document/controller.rs:10153-10166``."""
    model = _rich_compound(CompoundOperation.EXCLUDE)
    expand_compound_shape(model)
    kids = _children_by_left_edge(model)
    assert len(kids) == 2, "XOR of two overlapping rects -> 2 rings"
    for i, (want_x, want_w) in enumerate(((0.0, 5.0), (10.0, 5.0))):
        bx, _, bw, _ = _polygon_point_bbox(kids[i])
        assert abs(bx - want_x) < 1e-9 and abs(bw - want_w) < 1e-9, (
            f"ring {i} should be x={want_x} w={want_w}, got x={bx} w={bw}"
        )
    _assert_ids_unique(model, "expand compound shape")


def test_expand_compound_shape_fragments_wear_fresh_distinct_ids():
    """Mirrors ``jas_dioxus/src/document/controller.rs:10173-10191``."""
    model = _rich_compound(CompoundOperation.EXCLUDE)
    before = element_ids(model.document)
    assert {"cs-1", "op-back", "op-front"} <= before, (
        f"the avoid-set must see the compound AND its operands: {before!r}"
    )
    expand_compound_shape(model)
    kids = _children_by_left_edge(model)
    assert len(kids) == 2
    a, b = kids[0].id, kids[1].id
    assert a is not None and b is not None
    assert a != b, "two fragments of one expansion may not share an id"
    assert a not in before and b not in before


def test_expand_compound_shape_single_ring_keeps_its_identity():
    """Mirrors ``jas_dioxus/src/document/controller.rs:10218-10231``."""
    model = _rich_compound(CompoundOperation.UNION)
    expand_compound_shape(model)
    out = _only_child(model)
    bx, by, bw, bh = _polygon_point_bbox(out)
    assert (
        abs(bx - 0.0) < 1e-9
        and abs(by - 0.0) < 1e-9
        and abs(bw - 15.0) < 1e-9
        and abs(bh - 10.0) < 1e-9
    ), f"union bbox should be [0..15]x[0..10], got {bx},{by},{bw},{bh}"
    assert out.id == "cs-1"
    _assert_ids_unique(model, "expand compound shape (single ring)")


def test_expand_compound_shape_fragments_copy_the_unspoken_fields():
    """Mirrors ``jas_dioxus/src/document/controller.rs:10196-10211``
    (without ``name`` and ``tool_origin``, which Python's ``CompoundShape`` lacks).
    """
    model = _rich_compound(CompoundOperation.EXCLUDE)
    expand_compound_shape(model)
    kids = _children_by_left_edge(model)
    assert len(kids) == 2
    for kid in kids:
        assert kid.opacity == 0.25
        assert kid.blend_mode is BlendMode.MULTIPLY
        assert kid.visibility is Visibility.OUTLINE
        assert kid.mask == _a_mask()
        assert kid.fill is not None and kid.stroke is not None


# ── Ten additional arms pinning decisions left unpinned above ──────────


def test_make_compound_shape_needs_two_selected_siblings():
    """One selected path or two in different parents is a no-op."""
    doc_one = Document(
        layers=(Layer(name="L0", children=(Rect(0.0, 0.0, 10.0, 10.0),)),),
        selected_layer=0,
        selection=Selection.of([ElementSelection.all((0, 0))]),
    )
    model_one = Model(document=doc_one)
    make_compound_shape(model_one)
    assert model_one.document is doc_one

    doc_diff_parents = Document(
        layers=(
            Layer(name="L0", children=(Rect(0.0, 0.0, 10.0, 10.0),)),
            Layer(name="L1", children=(Rect(5.0, 0.0, 10.0, 10.0),)),
        ),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((1, 0)),
        ]),
    )
    model_diff = Model(document=doc_diff_parents)
    make_compound_shape(model_diff)
    assert model_diff.document is doc_diff_parents


def test_make_a_transform_on_the_back_operand_alone_is_not_unanimous():
    """Back carries a transform, front carries None -> wrapper takes None."""
    t = Transform.translate(12.0, 34.0)
    model = _rich_pair(None, None, 0.5, 0.5, back_transform=t, front_transform=None)
    make_compound_shape(model, CompoundOperation.UNION)
    assert _only_child(model).transform is None


def test_release_two_compounds_in_one_parent_selects_each_ones_operands():
    """A 3-operand compound at (0,0), a rect at (0,1), and a 2-operand compound
    at (0,2): releasing both selects (0,0) (0,1) (0,2) (0,4) (0,5)."""
    cs1 = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(0.0, 0.0, 5.0, 5.0),
            Rect(2.0, 0.0, 5.0, 5.0),
            Rect(4.0, 0.0, 5.0, 5.0),
        ),
    )
    mid = Rect(20.0, 0.0, 5.0, 5.0)
    cs2 = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(30.0, 0.0, 5.0, 5.0),
            Rect(32.0, 0.0, 5.0, 5.0),
        ),
    )
    doc = Document(
        layers=(Layer(name="L0", children=(cs1, mid, cs2)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 2)),
        ]),
    )
    model = Model(document=doc)
    release_compound_shape(model)
    assert len(model.document.layers[0].children) == 6
    assert [es.path for es in model.document.selection] == [
        (0, 0),
        (0, 1),
        (0, 2),
        (0, 4),
        (0, 5),
    ]


def test_release_counts_the_offset_only_inside_its_own_parent():
    """A 3-operand compound inside a group at (0,0,0) and a 2-operand one at
    (0,1): selection is (0,0,0) (0,0,1) (0,0,2) (0,1) (0,2)."""
    cs_in_group = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(0.0, 0.0, 5.0, 5.0),
            Rect(2.0, 0.0, 5.0, 5.0),
            Rect(4.0, 0.0, 5.0, 5.0),
        ),
    )
    grp = Group(children=(cs_in_group,))
    cs_top = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(30.0, 0.0, 5.0, 5.0),
            Rect(32.0, 0.0, 5.0, 5.0),
        ),
    )
    doc = Document(
        layers=(Layer(name="L0", children=(grp, cs_top)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    release_compound_shape(model)
    assert [es.path for es in model.document.selection] == [
        (0, 0, 0),
        (0, 0, 1),
        (0, 0, 2),
        (0, 1),
        (0, 2),
    ]


def test_release_a_group_and_its_own_compound_selected_together_releases_it_once():
    """Selecting both a group and the compound inside it deduplicates the path."""
    cs = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(0.0, 0.0, 5.0, 5.0),
            Rect(2.0, 0.0, 5.0, 5.0),
        ),
    )
    grp = Group(children=(cs,))
    doc = Document(
        layers=(Layer(name="L0", children=(grp,)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 0, 0)),
        ]),
    )
    model = Model(document=doc)
    release_compound_shape(model)
    group_after = model.document.layers[0].children[0]
    assert isinstance(group_after, Group)
    assert len(group_after.children) == 2
    assert [es.path for es in model.document.selection] == [(0, 0, 0), (0, 0, 1)]


def test_expand_a_failed_mint_aborts_the_whole_edit():
    """A mint that always collides with existing ids leaves the document
    object untouched (both a repeated compound id and distinct pre-edit ids)."""
    model = _rich_compound(CompoundOperation.EXCLUDE)
    before = model.document
    expand_compound_shape(model, mint=lambda: "cs-1")
    assert model.document is before

    colliding = iter(["cs-1", "op-back"] * 200)
    expand_compound_shape(model, mint=lambda: next(colliding))
    assert model.document is before


def test_expand_selects_every_fragment_of_every_compound():
    """An EXCLUDE compound (2 rings) followed by a UNION compound (1 ring),
    both selected -> 3 polygons, selection (0,0) (0,1) (0,2)."""
    cs_exclude = CompoundShape(
        operation=CompoundOperation.EXCLUDE,
        operands=(
            Rect(0.0, 0.0, 10.0, 10.0),
            Rect(5.0, 0.0, 10.0, 10.0),
        ),
    )
    cs_union = CompoundShape(
        operation=CompoundOperation.UNION,
        operands=(
            Rect(30.0, 0.0, 10.0, 10.0),
            Rect(35.0, 0.0, 10.0, 10.0),
        ),
    )
    doc = Document(
        layers=(Layer(name="L0", children=(cs_exclude, cs_union)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    expand_compound_shape(model)
    children = model.document.layers[0].children
    assert len(children) == 3
    assert all(isinstance(c, Polygon) for c in children)
    assert [es.path for es in model.document.selection] == [(0, 0), (0, 1), (0, 2)]


def test_repeat_with_no_last_operation_changes_nothing():
    """Repeat Boolean Operation with ``last_boolean_op`` unset is a no-op."""
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=0.0, width=10.0, height=10.0, fill=BLUE),
    ]
    store = _store_with(shapes, [0, 1])
    before = json.dumps(store._document, sort_keys=True)
    _dispatch_action(store, "repeat_boolean_operation")
    assert json.dumps(store._document, sort_keys=True) == before


def test_repeat_after_a_compound_key_makes_a_compound_with_that_operation():
    """Repeat Boolean Operation with ``last_boolean_op='exclude_compound'``
    builds a compound shape with operation ``exclude``."""
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=0.0, width=10.0, height=10.0, fill=BLUE),
    ]
    store = _store_with(shapes, [0, 1], {"last_boolean_op": "exclude_compound"})
    _dispatch_action(store, "repeat_boolean_operation")
    children = store._document["layers"][0]["children"]
    assert len(children) == 1
    assert children[0]["type"] == "live"
    assert children[0]["kind"] == "compound_shape"
    assert children[0]["operation"] == "exclude"


def test_repeat_of_a_key_that_is_not_repeatable_changes_nothing():
    """Non-repeatable values of ``last_boolean_op`` change nothing."""
    shapes = [
        Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
        Rect(x=5.0, y=0.0, width=10.0, height=10.0, fill=BLUE),
    ]
    for non_repeatable in ("expand_compound_shape", "divide_compound", "nope"):
        store = _store_with(shapes, [0, 1], {"last_boolean_op": non_repeatable})
        before = json.dumps(store._document, sort_keys=True)
        _dispatch_action(store, "repeat_boolean_operation")
        assert json.dumps(store._document, sort_keys=True) == before, non_repeatable


def test_a_survivor_whose_matrix_has_no_inverse_keeps_its_place():
    """Mirrors the Rust test of the same name: a square drawn 1e8 wide and
    scaled down to 10. The survivor drops the matrix and keeps the points where
    they are seen. The shared cases cannot say this: their text rounds a matrix
    to six decimals."""
    tiny = Transform(a=1e-7, b=0.0, c=0.0, d=1e-7, e=5.0, f=0.0)
    assert tiny.inverse() is None
    cutter = Rect(x=0.0, y=0.0, width=10.0, height=10.0)
    survivor = Rect(x=0.0, y=0.0, width=1e8, height=1e8, transform=tiny)
    doc = Document(
        layers=(Layer(name="L0", children=(cutter, survivor)),),
        selected_layer=0,
        selection=Selection.of([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model(document=doc)
    apply_destructive_boolean(model, "subtract_back")
    (child,) = model.document.layers[0].children
    assert child.transform is None
    assert child.bounds() == pytest.approx((10.0, 0.0, 5.0, 10.0), abs=1e-6)


def test_release_and_expand_compound_remap_layers_panel_state_and_focus():
    """``release_compound_shape`` and ``expand_compound_shape`` in
    ``boolean_law`` commit via ``edit_document_with_remap`` so open Layers
    panel paths and mask focus follow shifted siblings across the edit, undo,
    and redo (including when the compound is inside a ``TransformedElem``)."""
    from document.model import EditingTarget
    from geometry.element import Mask, TransformedElem

    def _wrapped_and_trailing(x2: float):
        cs = CompoundShape(
            operation=CompoundOperation.UNION,
            operands=(
                Rect(x=0.0, y=0.0, width=10.0, height=10.0, fill=RED),
                Rect(x=x2, y=0.0, width=10.0, height=10.0, fill=BLUE),
            ),
        )
        wrapper = TransformedElem(
            child=cs,
            matrix=Transform.scale(2.0, 3.0),
            scale_strokes=False,
        )
        trailing = Group(
            children=(Rect(x=90.0, y=0.0, width=10.0, height=10.0),),
            mask=Mask(subtree=(Rect(x=90.0, y=0.0, width=5.0, height=5.0),)),
        )
        doc = Document(
            layers=(Layer(name="L0", children=(wrapper, trailing)),),
            selected_layer=0,
            selection=Selection.of([ElementSelection.all((0, 0, 0))]),
        )
        model = Model(document=doc)
        model.layers_collapsed = {(0, 1)}
        model.layers_isolation_stack = [(0,), (0, 1)]
        model.layers_renaming = (0, 1, 0)
        model.layers_panel_selection = [(0, 0), (0, 1)]
        model.editing_target = EditingTarget.mask((0, 1))
        model.mask_isolation_path = (0, 1)
        return model

    # 1. Release: 1 wrapper -> 2 rects shifts trailing group (0, 1) -> (0, 2).
    m_rel = _wrapped_and_trailing(x2=5.0)
    release_compound_shape(m_rel)
    assert m_rel.layers_collapsed == {(0, 2)}
    assert m_rel.layers_isolation_stack == [(0,), (0, 2)]
    assert m_rel.layers_renaming == (0, 2, 0)
    assert m_rel.layers_panel_selection == [(0, 2)]
    assert m_rel.editing_target == EditingTarget.mask((0, 2))
    assert m_rel.mask_isolation_path == (0, 2)
    m_rel.undo()
    assert m_rel.layers_collapsed == {(0, 1)}
    assert m_rel.layers_isolation_stack == [(0,), (0, 1)]
    assert m_rel.layers_renaming == (0, 1, 0)
    assert m_rel.layers_panel_selection == [(0, 1)]
    assert m_rel.editing_target == EditingTarget.mask((0, 1))
    assert m_rel.mask_isolation_path == (0, 1)
    m_rel.redo()
    assert m_rel.layers_collapsed == {(0, 2)}
    assert m_rel.editing_target == EditingTarget.mask((0, 2))
    assert m_rel.mask_isolation_path == (0, 2)

    # 2. Expand (disjoint operands -> 2 polygons): shifts (0, 1) -> (0, 2).
    m_exp = _wrapped_and_trailing(x2=40.0)
    expand_compound_shape(m_exp)
    assert m_exp.layers_collapsed == {(0, 2)}
    assert m_exp.layers_isolation_stack == [(0,), (0, 2)]
    assert m_exp.layers_renaming == (0, 2, 0)
    assert m_exp.layers_panel_selection == [(0, 2)]
    assert m_exp.editing_target == EditingTarget.mask((0, 2))
    assert m_exp.mask_isolation_path == (0, 2)
    m_exp.undo()
    assert m_exp.layers_collapsed == {(0, 1)}
    assert m_exp.editing_target == EditingTarget.mask((0, 1))
    assert m_exp.mask_isolation_path == (0, 1)
    m_exp.redo()
    assert m_exp.layers_collapsed == {(0, 2)}
    assert m_exp.editing_target == EditingTarget.mask((0, 2))
    assert m_exp.mask_isolation_path == (0, 2)
