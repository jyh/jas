"""Align-panel apply law (reference arm).

Mirrors Rust's ``jas_dioxus/src/interpreter/align_host.rs`` tests and
``jas_dioxus/src/algorithms/align.rs`` (``mod resolvedalign``) for every branch
the shared ``test_fixtures/actions/align.json`` corpus (which runs in Selection
mode on plain rects) does not reach:

(a) Artboard mode aligns to the Artboards panel's selected artboard, else the
    first.
(b) Key Object mode leaves the key and moves the rest, and without a key
    changes nothing.
(c) Distribute Spacing uses the explicit gap only in Key Object mode with a
    designated key.
(d) Use Preview Bounds counts the stroke.
(e) A symbol instance aligns by its resolved drawn edge (RESOLVEDALIGN).
(f) One selected element in Artboard mode does not move.
(g) Every Align panel button's own effect key is one of the fourteen hosted by
    ``workspace_interpreter.align_law``.
(h) Shared ``test_fixtures/align_input/align_input.json`` corpus (20 cases).
(i) ``PANEL_KEYS`` and ``_ALIGN_TO_VALUES`` match ``workspace/panels/align.yaml``.
(j) A dangling key path leaves the document and undo stack unchanged.
(k) Artboard mode with no artboards falls back to the selection union.
(l) Distribute Spacing ignores the explicit gap outside Key Object mode even
    when a key path is set.
(m) Distribute Vertical Spacing uses the explicit gap in Key Object mode.
(n) Use Preview Bounds still inflates a stroked leaf inside a ``Group``.
"""

from __future__ import annotations

import json
import pathlib

import pytest

from workspace_interpreter.align_law import (
    ALIGN_OPS,
    ALIGN_PANEL,
    PANEL_KEYS,
    AlignInput,
    _ALIGN_TO_VALUES,
    apply_align_to_document,
    is_align_op,
)
from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path, panel_content_id

_op_layer_on_path()

from document.artboard import Artboard
from document.document import Document, ElementSelection, Selection
from geometry.element import Color, Fill, Group, Layer, Rect, ReferenceElem, Stroke
from geometry.test_json import document_to_test_json

ROOT = pathlib.Path(__file__).resolve().parents[2]
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))
ALIGN_INPUT_CORPUS_PATH = ROOT / "test_fixtures" / "align_input" / "align_input.json"
_ALIGN_INPUT_CASES = json.loads(ALIGN_INPUT_CORPUS_PATH.read_text(encoding="utf-8"))["cases"]
assert _ALIGN_INPUT_CASES, "align_input corpus must be non-empty"


def _rect(x: float, y: float, w: float, h: float, *, stroke_width: float | None = None,
          elem_id: str | None = None) -> Rect:
    stroke = Stroke(color=Color.BLACK, width=stroke_width) if stroke_width is not None else None
    return Rect(
        x=x,
        y=y,
        width=w,
        height=h,
        fill=Fill(color=Color.BLACK),
        stroke=stroke,
        id=elem_id,
    )


def _artboard(ab_id: str, x: float, y: float, w: float, h: float) -> Artboard:
    return Artboard(id=ab_id, name=ab_id, x=x, y=y, width=w, height=h)


def _store_with(
    elements,
    selected: list[int],
    *,
    artboards: list[Artboard] | None = None,
    symbols: list | None = None,
    align_panel: dict | None = None,
    artboard_selection: list[str] | None = None,
) -> StateStore:
    layer = Layer(children=tuple(elements), name="L")
    sel = Selection.of([ElementSelection.all((0, i)) for i in selected])
    doc = Document(
        layers=(layer,),
        selected_layer=0,
        selection=sel,
        artboards=tuple(artboards) if artboards else (),
        symbols=tuple(symbols) if symbols else (),
    )
    store = StateStore(
        defaults=state_defaults(W["state"]),
        document=json.loads(document_to_test_json(doc)),
    )
    for pid, spec in W["panels"].items():
        store.init_panel(pid, panel_state_defaults(spec))
    if align_panel:
        for k, v in align_panel.items():
            store.set_panel(ALIGN_PANEL, k, v)
    if artboard_selection is not None:
        store.set_panel(
            panel_content_id("artboards"),
            "artboards_panel_selection",
            list(artboard_selection),
        )
    # Build the held Model before the action so undo state reflects only the op.
    store._held_model()
    return store


def _dispatch_align(store: StateStore, action: str) -> None:
    diagnostics: list = []
    run_effects(
        [{"dispatch": action}],
        {},
        store,
        actions=W["actions"],
        dialogs=W["dialogs"],
        diagnostics=diagnostics,
    )
    store._held_model().commit_txn()
    unknown = [d for d in diagnostics if d.get("reason") == "unknown_effect"]
    assert not unknown, f"unexpected unknown_effect diagnostics: {unknown}"


def _xs(store: StateStore) -> list[float]:
    children = store._held_model().document.layers[0].children
    return [c.x for c in children]


def _ys(store: StateStore) -> list[float]:
    children = store._held_model().document.layers[0].children
    return [c.y for c in children]


# (a) Artboard mode aligns to the Artboards panel's selected artboard, else the first.
def test_align_to_artboard_uses_the_selected_artboard_else_the_first():
    boards = [
        _artboard("aaa", 0.0, 0.0, 100.0, 100.0),
        _artboard("bbb", 200.0, 0.0, 100.0, 100.0),
    ]
    rects = [_rect(50.0, 0.0, 10.0, 10.0), _rect(70.0, 0.0, 10.0, 10.0)]

    first = _store_with(rects, [0, 1], artboards=boards, align_panel={"align_to": "artboard"})
    _dispatch_align(first, "align_left")
    assert _xs(first) == [0.0, 0.0], "no artboard selected: aligns to the first artboard"

    picked = _store_with(
        rects,
        [0, 1],
        artboards=boards,
        align_panel={"align_to": "artboard"},
        artboard_selection=["bbb"],
    )
    _dispatch_align(picked, "align_left")
    assert _xs(picked) == [200.0, 200.0], "aligns to the Artboards panel's selected artboard"


# (b) Key Object mode leaves the key and moves the rest, and with no key changes nothing.
def test_align_to_key_object_leaves_the_key_and_moves_the_rest():
    store = _store_with(
        [
            _rect(10.0, 0.0, 10.0, 10.0),
            _rect(50.0, 0.0, 10.0, 10.0),
            _rect(90.0, 0.0, 10.0, 10.0),
        ],
        [0, 1, 2],
        align_panel={
            "align_to": "key_object",
            "key_object_path": {"__path__": [0, 1]},
        },
    )
    _dispatch_align(store, "align_left")
    assert _xs(store) == [50.0, 50.0, 50.0]


def test_key_object_mode_without_a_key_is_unchanged():
    store = _store_with(
        [_rect(10.0, 0.0, 10.0, 10.0), _rect(50.0, 0.0, 10.0, 10.0)],
        [0, 1],
        align_panel={"align_to": "key_object", "key_object_path": None},
    )
    _dispatch_align(store, "align_left")
    assert _xs(store) == [10.0, 50.0]
    assert not store._held_model().can_undo


# (c) Distribute Spacing uses the explicit gap only with a key.
def test_distribute_spacing_uses_the_explicit_gap_only_with_a_key():
    rects = [
        _rect(10.0, 0.0, 10.0, 10.0),
        _rect(40.0, 0.0, 10.0, 10.0),
        _rect(100.0, 0.0, 10.0, 10.0),
    ]

    keyed = _store_with(
        rects,
        [0, 1, 2],
        align_panel={
            "align_to": "key_object",
            "key_object_path": {"__path__": [0, 0]},
            "distribute_spacing_value": 5.0,
        },
    )
    _dispatch_align(keyed, "distribute_horizontal_spacing")
    assert _xs(keyed) == [10.0, 25.0, 40.0]

    # Selection mode ignores the explicit gap (average mode): span 10..110 holds
    # 30 of width, so the two gaps are 35 each -> 10, 55, 100.
    avg = _store_with(
        rects,
        [0, 1, 2],
        align_panel={
            "align_to": "selection",
            "distribute_spacing_value": 5.0,
        },
    )
    _dispatch_align(avg, "distribute_horizontal_spacing")
    assert _xs(avg) == [10.0, 55.0, 100.0]


# (d) Use Preview Bounds counts the stroke.
def test_preview_bounds_count_the_stroke():
    # Two rects both at x=10; the second has a 10pt stroke so its preview left
    # edge is 5. Geometric mode: already aligned (unchanged). Preview mode: the
    # first moves left by 5 to meet it.
    geo = _store_with(
        [_rect(10.0, 0.0, 10.0, 10.0), _rect(10.0, 20.0, 10.0, 10.0, stroke_width=10.0)],
        [0, 1],
        align_panel={"use_preview_bounds": False},
    )
    _dispatch_align(geo, "align_left")
    assert _xs(geo) == [10.0, 10.0]
    assert not geo._held_model().can_undo

    prev = _store_with(
        [_rect(10.0, 0.0, 10.0, 10.0), _rect(10.0, 20.0, 10.0, 10.0, stroke_width=10.0)],
        [0, 1],
        align_panel={"use_preview_bounds": True},
    )
    _dispatch_align(prev, "align_left")
    assert _xs(prev) == [5.0, 10.0]
    assert prev._held_model().can_undo


# (e) A symbol instance aligns by its drawn edge (RESOLVEDALIGN).
def test_align_right_moves_a_symbol_instance_by_its_drawn_edge():
    master = _rect(5.0, 7.0, 10.0, 20.0, elem_id="m1")
    instance = ReferenceElem(target="m1", id="i1")
    anchor = _rect(100.0, 100.0, 10.0, 10.0)

    store = _store_with(
        [instance, anchor],
        [0, 1],
        symbols=[master],
    )
    _dispatch_align(store, "align_right")
    children = store._held_model().document.layers[0].children
    moved_inst, moved_anchor = children[0], children[1]
    assert isinstance(moved_inst, ReferenceElem)
    assert moved_inst.transform is not None
    assert moved_inst.transform.e == pytest.approx(95.0)
    assert moved_inst.transform.f == pytest.approx(0.0)
    assert isinstance(moved_anchor, Rect)
    assert moved_anchor.x == 100.0
    assert moved_anchor.y == 100.0


# (f) One selected element in Artboard mode does not move.
def test_one_selected_element_in_artboard_mode_does_not_move():
    # In Selection mode a single element's reference is its own box, so it
    # already sits at its own edge even without the fewer-than-two guard.
    # Artboard mode puts the reference at x=0 while the lone element sits at
    # x=30, so dropping the guard moves it to 0.
    store = _store_with(
        [_rect(10.0, 0.0, 10.0, 10.0), _rect(30.0, 0.0, 10.0, 10.0)],
        [1],
        artboards=[_artboard("aaa", 0.0, 0.0, 100.0, 100.0)],
        align_panel={"align_to": "artboard"},
    )
    _dispatch_align(store, "align_left")
    assert _xs(store) == [10.0, 30.0]
    assert not store._held_model().can_undo


# (g) Every Align panel button's own effect key is one of the fourteen.
def test_this_host_runs_every_align_panel_button():
    def _dispatched(node, out: list[str]) -> None:
        if isinstance(node, dict):
            d = node.get("dispatch")
            if isinstance(d, str):
                out.append(d)
            for v in node.values():
                _dispatched(v, out)
        elif isinstance(node, list):
            for v in node:
                _dispatched(v, out)

    panel = W["panels"][ALIGN_PANEL]
    actions: list[str] = []
    _dispatched(panel, actions)
    actions = sorted(set(actions))
    assert actions, "walk found no button on align_panel_content"

    keys: list[str] = []
    for name in actions:
        effects = W["actions"][name]["effects"]
        own = []
        for eff in effects:
            if eff == "snapshot":
                continue
            assert isinstance(eff, dict) and len(eff) == 1, f"{name}: {eff!r}"
            own.append(next(iter(eff)))
        assert len(own) == 1, f"{name} runs {own!r}"
        assert is_align_op(own[0]), f"{name}'s effect {own[0]!r} is not hosted"
        keys.append(own[0])

    assert len(set(keys)) == len(actions), f"each button its own op: {keys!r}"
    assert set(keys) == set(ALIGN_OPS), f"button keys {sorted(keys)} != ALIGN_OPS {sorted(ALIGN_OPS)}"


# (h) Shared align_input corpus.
@pytest.mark.parametrize("case", _ALIGN_INPUT_CASES, ids=[c["name"] for c in _ALIGN_INPUT_CASES])
def test_the_align_input_corpus(case):
    store = StateStore()
    store.init_panel(ALIGN_PANEL, panel_state_defaults(W["panels"][ALIGN_PANEL]))
    for k, v in case["panel"].items():
        store.set_panel(ALIGN_PANEL, k, v)
    got = AlignInput.from_panel_state(store.get_panel_state(ALIGN_PANEL))
    exp = case["expected"]
    exp_path = tuple(exp["key_object_path"]) if exp["key_object_path"] is not None else None
    assert got.align_to == exp["align_to"]
    assert got.key_object_path == exp_path
    assert isinstance(got.distribute_spacing, float)
    assert got.distribute_spacing == float(exp["distribute_spacing"])
    assert isinstance(got.use_preview_bounds, bool)
    assert got.use_preview_bounds is exp["use_preview_bounds"]


# (i) PANEL_KEYS and _ALIGN_TO_VALUES match workspace/panels/align.yaml.
def test_the_input_builder_reads_the_keys_align_yaml_declares():
    declared = panel_state_defaults(W["panels"][ALIGN_PANEL])
    for k in PANEL_KEYS:
        assert k in declared, f"{k!r} is not an align panel state key"
    assert len(PANEL_KEYS) == len(declared), (
        f"every declared key is read: {sorted(declared)}"
    )


def test_align_to_names_match_the_yaml_enum():
    declared_values = W["panels"][ALIGN_PANEL]["state"]["align_to"]["values"]
    assert _ALIGN_TO_VALUES == frozenset(declared_values)


# (j) A dangling key path changes nothing and leaves no undo step.
def test_a_dangling_key_path_is_unchanged():
    store = _store_with(
        [_rect(10.0, 0.0, 10.0, 10.0), _rect(50.0, 0.0, 10.0, 10.0)],
        [0, 1, 9],
        align_panel={
            "align_to": "key_object",
            "key_object_path": {"__path__": [0, 9]},
        },
    )
    _dispatch_align(store, "align_left")
    assert _xs(store) == [10.0, 50.0]
    assert not store._held_model().can_undo


# ALIGN.md §Panel state: a key object outside the selection is no key, even
# when a non-canvas selection change left its path in the panel state.
# Twin of Rust's `align_host::tests::a_key_outside_the_selection_is_unchanged`.
def test_a_key_outside_the_selection_is_unchanged():
    store = _store_with(
        [
            _rect(10.0, 0.0, 10.0, 10.0),
            _rect(50.0, 0.0, 10.0, 10.0),
            _rect(90.0, 0.0, 10.0, 10.0),
        ],
        [0, 2],
        align_panel={
            "align_to": "key_object",
            "key_object_path": {"__path__": [0, 1]},
        },
    )
    _dispatch_align(store, "align_left")
    assert _xs(store) == [10.0, 50.0, 90.0]
    assert not store._held_model().can_undo


# (k) Artboard mode with no artboards falls back to the selection union.
def test_artboard_mode_with_no_artboards_falls_back_to_selection_union():
    # Driven directly through apply_align_to_document on a Document with
    # artboards=(), because the store's held model repairs the at-least-one
    # artboard invariant.
    layer = Layer(
        children=(_rect(50.0, 0.0, 10.0, 10.0), _rect(70.0, 0.0, 10.0, 10.0)),
        name="L",
    )
    sel = Selection.of([ElementSelection.all((0, 0)), ElementSelection.all((0, 1))])
    doc = Document(layers=(layer,), selected_layer=0, selection=sel, artboards=())
    assert doc.artboards == ()

    out = apply_align_to_document(doc, "align_left", {"align_to": "artboard"})
    assert out is not None
    assert [c.x for c in out.layers[0].children] == [50.0, 50.0]


# (l) The explicit gap is ignored outside Key Object mode even with a key path set.
def test_distribute_spacing_ignores_explicit_gap_outside_key_object_mode_even_with_key_path():
    store = _store_with(
        [
            _rect(10.0, 0.0, 10.0, 10.0),
            _rect(40.0, 0.0, 10.0, 10.0),
            _rect(100.0, 0.0, 10.0, 10.0),
        ],
        [0, 1, 2],
        align_panel={
            "align_to": "selection",
            "key_object_path": {"__path__": [0, 0]},
            "distribute_spacing_value": 5.0,
        },
    )
    _dispatch_align(store, "distribute_horizontal_spacing")
    assert _xs(store) == [10.0, 55.0, 100.0]


# (m) Distribute Vertical Spacing uses the explicit gap in Key Object mode.
def test_distribute_vertical_spacing_uses_the_explicit_gap():
    store = _store_with(
        [
            _rect(0.0, 10.0, 10.0, 10.0),
            _rect(0.0, 40.0, 10.0, 10.0),
            _rect(0.0, 100.0, 10.0, 10.0),
        ],
        [0, 1, 2],
        align_panel={
            "align_to": "key_object",
            "key_object_path": {"__path__": [0, 0]},
            "distribute_spacing_value": 5.0,
        },
    )
    _dispatch_align(store, "distribute_vertical_spacing")
    assert _ys(store) == [10.0, 25.0, 40.0]


# (n) Use Preview Bounds still inflates a stroked leaf inside a Group.
def test_preview_bounds_inflates_a_stroked_leaf_inside_a_group():
    plain = _rect(10.0, 0.0, 10.0, 10.0)
    grouped = Group(children=(_rect(10.0, 20.0, 10.0, 10.0, stroke_width=10.0),))
    store = _store_with(
        [plain, grouped],
        [0, 1],
        align_panel={"use_preview_bounds": True},
    )
    _dispatch_align(store, "align_left")
    children = store._held_model().document.layers[0].children
    assert children[0].x == 5.0
    assert isinstance(children[1], Group)
    assert children[1].children[0].x == 10.0
