"""View / zoom effect law (reference arm).

Covers the three branches that the thirteen ``view_state.json`` action-corpus
cases cannot reach:

(a) ``fit_in_window`` on a document with no elements resets to zoom 1.0 centred
    on the document origin ``(viewport_w / 2, viewport_h / 2)``.
(b) ``min_zoom`` / ``max_zoom`` are read from ``store.preferences()["viewport"]``
    rather than hardcoded literals (visible only under a preference override).
(c) ``_compare_oracles`` names ``expected_view`` when the held Model's view
    state differs from the expectation.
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
