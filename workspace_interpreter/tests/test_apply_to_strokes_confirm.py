"""Brush Options' library_edit OK asks before it changes strokes (row 324).

`brush_options_confirm` in library_edit opens `apply_to_strokes_confirm` OVER
Brush Options (an `open_dialog` with `nested: true`), so Cancel returns to
Brush Options with the person's edits pending, and Apply closes the confirm,
commits through `brush.options_confirm` with Brush Options on top again, and
closes it. Until 2026-11-28 the OK committed at once and the confirm was
unreachable in every port (BRUSHES_TESTS BRP-102; flask's dialog census found
no opener).

These arms pin the DIALOG FLOW the spec states (using a document-less store,
where `brush.options_confirm` is a no-op; the commit law itself is pinned by
`test_fixtures/brush_confirm/cases.json` in `test_brush_confirm.py` and in
Rust's `effects.rs`, and by the dialog-action corpus): which dialog is open,
what the parent still holds, and that the library is untouched until Apply.
The actions and dialogs are read from the shipped `workspace.json`.
"""
from __future__ import annotations

import json
import os

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

ROOT = os.path.join(os.path.dirname(__file__), "..", "..", "workspace")
with open(os.path.join(ROOT, "workspace.json"), encoding="utf-8") as _f:
    _B = json.load(_f)
ACTIONS = _B["actions"]
DIALOGS = _B["dialogs"]
EDIT = {"mode": "library_edit", "library": "default_brushes", "brush_slug": "round_3pt"}


def _run(store: StateStore, effects: list, ctx: dict | None = None) -> None:
    run_effects(effects, ctx or {}, store, actions=ACTIONS, dialogs=DIALOGS)


def _edited_brush_options() -> StateStore:
    """Brush Options open in library_edit on `round_3pt`, its name edited."""
    with open(os.path.join(ROOT, "brushes", "default_brushes", "library.json"), encoding="utf-8") as f:
        lib = json.load(f)
    store = StateStore()
    store.set_data({"brush_libraries": {"default_brushes": lib}})
    _run(store, ACTIONS["open_brush_options"]["effects"], {"param": EDIT})
    assert store.get_dialog_id() == "brush_options"
    assert store.get_dialog("brush_name") == "3 pt. Round"
    store.set_dialog("brush_name", "Round Three")
    return store


def _ok(store: StateStore) -> None:
    _run(store, [{"dispatch": {"action": "brush_options_confirm",
                               "params": {k: json.dumps(v) for k, v in EDIT.items()}}}])


def _library_name(store: StateStore) -> str:
    return store.get_data_path("brush_libraries.default_brushes.brushes")[1]["name"]


def test_library_edit_ok_opens_the_confirm_over_brush_options():
    store = _edited_brush_options()
    _ok(store)
    assert store.get_dialog_id() == "apply_to_strokes_confirm"
    assert store.dialog_depth() == 2, "the confirm is pushed OVER Brush Options"
    assert (store.get_dialog_params() or {}).get("brush_name") == "Round Three", \
        "the confirm names the edited brush"
    assert _library_name(store) == "3 pt. Round", "nothing changes before Apply"


def test_cancel_on_the_confirm_returns_to_brush_options_with_the_edit_pending():
    store = _edited_brush_options()
    _ok(store)
    _run(store, [{"dispatch": {"action": "dismiss_dialog", "params": {}}}])
    assert store.get_dialog_id() == "brush_options"
    assert store.get_dialog("brush_name") == "Round Three"
    assert _library_name(store) == "3 pt. Round"


def test_apply_closes_the_confirm_and_then_brush_options():
    store = _edited_brush_options()
    _ok(store)
    _run(store, ACTIONS["apply_brush_changes_to_strokes"]["effects"],
         {"param": {"library": "default_brushes", "brush_slug": "round_3pt"}})
    assert store.get_dialog_id() is None
    assert store.dialog_depth() == 0


def test_create_ok_still_commits_without_a_confirm():
    # The `if:` routes only library_edit to the confirm; create keeps its
    # OK (the per-app commit, then close), so no confirm opens.
    store = StateStore()
    _run(store, ACTIONS["open_brush_options"]["effects"], {"param": {"mode": "create"}})
    _run(store, [{"dispatch": {"action": "brush_options_confirm", "params": {"mode": '"create"'}}}])
    assert store.get_dialog_id() is None


def test_nested_with_no_dialog_open_opens_it_plainly():
    # SCHEMA.md: with no dialog open, `nested` changes nothing.
    store = StateStore()
    _run(store, [{"open_dialog": {"id": "apply_to_strokes_confirm", "nested": True,
                                  "params": {"brush_name": "'x'"}}}])
    assert store.get_dialog_id() == "apply_to_strokes_confirm"
    assert store.dialog_depth() == 1
    _run(store, [{"close_dialog": None}])
    assert store.get_dialog_id() is None
