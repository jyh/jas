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

from workspace_interpreter.boolean_law import (
    DEFAULT_PRECISION,
    DEFAULT_SIMPLIFY_PRECISION,
    DESTRUCTIVE_BOOLEAN_OPS,
    BooleanOptions,
    apply_destructive_boolean,
    collapse_collinear_points,
    destructive_op_name,
    run_destructive_boolean,
)
from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

_op_layer_on_path()

from document.document import Document, ElementSelection, Selection
from document.model import Model
from geometry.element import (
    BlendMode,
    ClosePath,
    Color,
    Ellipse,
    Fill,
    FillRule,
    Group,
    Layer,
    LineTo,
    MoveTo,
    Path,
    Polygon,
    Rect,
    Stroke,
    StrokeWidthPoint,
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
