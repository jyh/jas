"""View / zoom effect law (reference arm).

Covers the ten branches that the thirteen ``view_state.json`` action-corpus
cases cannot reach:

(a) ``fit_in_window`` on a document with no elements resets to zoom 1.0 centred
    on the document origin ``(viewport_w / 2, viewport_h / 2)``.
(b) ``min_zoom`` / ``max_zoom`` are read from ``store.preferences()["viewport"]``
    rather than hardcoded literals (visible only under a preference override).
(c) ``_compare_oracles`` names ``expected_view`` when the held Model's view
    state differs from the expectation.
(d) ``fit_rect_into_viewport`` clamps the fitted zoom to ``max_zoom``.
(e) ``zoom_set`` clamps its target zoom before recentring the viewport.
(f) ``StateStore.apply_view`` reads ``viewport.min_zoom`` from preferences.
(g) ``apply_view_effect`` forwards ``min_zoom`` / ``max_zoom`` to ``doc.zoom.fit_rect``.
(h) ``_compare_oracles`` checks every key of ``expected_view``, not only the first.
(i) ``zoom_apply`` treats an anchor at ``0.0`` as the top-left corner, not the centre.
(j) ``apply_view_effect`` passes ``args["padding"]`` to ``doc.zoom.fit_rect``.
"""

from __future__ import annotations

import json
import pathlib

from workspace_interpreter.effects import run_effects
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import StateStore, _op_layer_on_path
from workspace_interpreter.tests.test_action_corpus import _compare_oracles

_op_layer_on_path()

from document.document import Document
from geometry.element import Layer
from geometry.test_json import document_to_test_json

ROOT = pathlib.Path(__file__).resolve().parents[2]
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))


def _store_with_view(
    *,
    zoom_level: float = 1.0,
    view_offset_x: float = 0.0,
    view_offset_y: float = 0.0,
    viewport_w: float = 800.0,
    viewport_h: float = 600.0,
) -> StateStore:
    doc = Document(layers=(Layer(children=(), name="L"),), selected_layer=0)
    store = StateStore(
        defaults=state_defaults(W["state"]),
        document=json.loads(document_to_test_json(doc)),
    )
    for pid, spec in W["panels"].items():
        store.init_panel(pid, panel_state_defaults(spec))
    model = store._held_model()
    model.zoom_level = float(zoom_level)
    model.view_offset_x = float(view_offset_x)
    model.view_offset_y = float(view_offset_y)
    model.viewport_w = float(viewport_w)
    model.viewport_h = float(viewport_h)
    return store


def _dispatch(store: StateStore, action: str, params: dict | None = None) -> None:
    action_spec = W["actions"][action]
    merged = dict(params or {})
    for pname, pdef in (action_spec.get("params") or {}).items():
        if pname not in merged and isinstance(pdef, dict) and "default" in pdef:
            merged[pname] = pdef["default"]
    diagnostics: list = []
    run_effects(
        action_spec["effects"],
        {"param": merged},
        store,
        actions=W["actions"],
        dialogs=W["dialogs"],
        diagnostics=diagnostics,
    )
    unknown = [d for d in diagnostics if d.get("reason") == "unknown_effect"]
    assert not unknown, f"unexpected unknown_effect diagnostics: {unknown}"


# (a) fit_in_window on an empty document resets to (1.0, viewport_w/2, viewport_h/2).
def test_fit_in_window_empty_document_resets_to_origin_centered():
    store = _store_with_view(
        zoom_level=3.0,
        view_offset_x=500.0,
        view_offset_y=400.0,
        viewport_w=800.0,
        viewport_h=600.0,
    )
    _dispatch(store, "fit_in_window")
    model = store._held_model()
    assert (model.zoom_level, model.view_offset_x, model.view_offset_y) == (
        1.0,
        400.0,
        300.0,
    )
    assert not model.can_undo


# (b) zoom limits follow store.preferences()["viewport"] overrides, not literals.
def test_zoom_in_clamps_to_overridden_max_zoom_preference():
    store = _store_with_view(zoom_level=9.0, viewport_w=800.0, viewport_h=600.0)
    store._preference_overrides["viewport.max_zoom"] = 10.0
    _dispatch(store, "zoom_in")
    model = store._held_model()
    assert model.zoom_level == 10.0
    assert not model.can_undo


# (c) _compare_oracles names expected_view when the held Model's view differs.
def test_compare_oracles_names_expected_view_on_mismatch():
    store = _store_with_view(zoom_level=1.0)
    mismatches = _compare_oracles({"expected_view": {"zoom_level": 2.0}}, store)
    assert "expected_view" in mismatches


def _view(store: StateStore) -> tuple[float, float, float]:
    model = store._held_model()
    return (model.zoom_level, model.view_offset_x, model.view_offset_y)


# (d) fit_rect_into_viewport clamps the fitted zoom to max_zoom (64).
def test_fit_rect_clamps_to_default_max_zoom():
    store = _store_with_view()
    store.apply_view(
        "doc.zoom.fit_rect",
        {
            "rect_x": 0.0,
            "rect_y": 0.0,
            "rect_w": 1.0,
            "rect_h": 1.0,
            "padding": 0.0,
        },
    )
    assert _view(store) == (64.0, 368.0, 268.0)


# (e) zoom_set clamps to max_zoom before recentring the viewport.
def test_zoom_set_clamps_and_recentres_on_clamped_zoom():
    store = _store_with_view()
    store.apply_view("doc.zoom.set", {"level": 100.0})
    assert _view(store) == (64.0, -25200.0, -18900.0)


# (f) StateStore.apply_view reads viewport.min_zoom from preferences.
def test_zoom_to_actual_size_clamps_to_overridden_min_zoom_preference():
    store = _store_with_view(
        zoom_level=4.0,
        view_offset_x=-300.0,
        view_offset_y=-200.0,
    )
    store._preference_overrides["viewport.min_zoom"] = 2.0
    _dispatch(store, "zoom_to_actual_size")
    assert _view(store) == (2.0, 50.0, 50.0)
    assert not store._held_model().can_undo


# (g) apply_view_effect forwards min_zoom / max_zoom on doc.zoom.fit_rect.
def test_fit_rect_clamps_to_overridden_max_zoom_preference():
    store = _store_with_view()
    store._preference_overrides["viewport.max_zoom"] = 10.0
    store.apply_view(
        "doc.zoom.fit_rect",
        {
            "rect_x": 0.0,
            "rect_y": 0.0,
            "rect_w": 1.0,
            "rect_h": 1.0,
            "padding": 0.0,
        },
    )
    assert _view(store) == (10.0, 395.0, 295.0)


# (h) _compare_oracles checks every key of expected_view, not only the first.
def test_compare_oracles_checks_every_expected_view_key():
    store = _store_with_view(
        zoom_level=2.0,
        view_offset_x=-100.0,
        view_offset_y=-50.0,
    )
    expected = {
        "zoom_level": 2.0,
        "view_offset_x": -100.0,
        "view_offset_y": -50.0,
    }
    assert "expected_view" not in _compare_oracles({"expected_view": expected}, store)
    for key in ("zoom_level", "view_offset_x", "view_offset_y"):
        bad = dict(expected)
        bad[key] = expected[key] + 1.0
        mismatches = _compare_oracles({"expected_view": bad}, store)
        assert "expected_view" in mismatches, (
            f"expected_view missed mismatch on {key!r}"
        )


# (i) zoom_apply treats anchor 0.0 as top-left, not the viewport centre sentinel.
def test_zoom_in_with_zero_anchor_anchors_at_top_left():
    store = _store_with_view(
        zoom_level=2.0,
        view_offset_x=-100.0,
        view_offset_y=-50.0,
    )
    _dispatch(store, "zoom_in", {"anchor_x": 0.0, "anchor_y": 0.0})
    assert _view(store) == (2.4, -120.0, -60.0)


# (j) doc.zoom.fit_rect uses args["padding"] rather than a hardcoded literal.
def test_fit_rect_applies_caller_padding():
    store = _store_with_view()
    store.apply_view(
        "doc.zoom.fit_rect",
        {
            "rect_x": 0.0,
            "rect_y": 0.0,
            "rect_w": 100.0,
            "rect_h": 100.0,
            "padding": 50.0,
        },
    )
    assert _view(store) == (5.0, 150.0, 50.0)
