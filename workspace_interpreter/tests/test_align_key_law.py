"""Align key-object Panel state law (ALIGN.md §Panel state) in the reference.

Pins ``workspace_interpreter.align_law.key_object_survives`` and
``StateStore._align_key_law`` across every write route on the held Model
(unbracketed selection writes, ``edit_document``, ``group`` dispatch, ``undo``,
and store-dict syncs through ``_held_model``).
"""

from __future__ import annotations

import dataclasses
from collections.abc import Sequence

from workspace_interpreter.align_law import ALIGN_PANEL
from workspace_interpreter.state_store import StateStore, _op_layer_on_path
from workspace_interpreter.tests.test_align_law import (
    _dispatch_align,
    _rect,
    _store_with,
)

_op_layer_on_path()

from document.document import ElementSelection, Selection
from geometry.element import translate_element


def _three_rects_store(
    *,
    key: Sequence[int] | None = (0, 1),
    global_key: Sequence[int] | None = None,
) -> StateStore:
    rects = [
        _rect(10.0, 0.0, 10.0, 10.0),
        _rect(50.0, 0.0, 10.0, 10.0),
        _rect(90.0, 0.0, 10.0, 10.0),
    ]
    align_panel = {
        "align_to": "key_object",
        "key_object_path": (
            {"__path__": list(key)} if key is not None else None
        ),
    }
    store = _store_with(rects, [0, 1, 2], align_panel=align_panel)
    if global_key is not None:
        store.set("align_key_object_path", {"__path__": list(global_key)})
    return store


def _write_selection(store: StateStore, indices: Sequence[int]) -> None:
    model = store._held_model()
    sel = Selection.of([ElementSelection.all((0, i)) for i in indices])
    model.set_document_unbracketed(dataclasses.replace(model.document, selection=sel))


def _move_child(store: StateStore, index: int, dx: float) -> None:
    model = store._held_model()
    doc = model.document
    path = (0, index)
    elem = doc.get_element(path)
    model.edit_document(doc.replace_element(path, translate_element(elem, dx, 0.0)))


def test_a_write_that_keeps_the_selection_keeps_a_moved_key():
    store = _three_rects_store()
    _move_child(store, 1, 5.0)
    assert store.get_panel(ALIGN_PANEL, "key_object_path") == {"__path__": [0, 1]}


def test_a_selection_change_that_keeps_the_key_keeps_it():
    store = _three_rects_store()
    _write_selection(store, [1, 2])
    assert store.get_panel(ALIGN_PANEL, "key_object_path") == {"__path__": [0, 1]}


def test_a_selection_change_that_leaves_the_key_out_clears_both_copies():
    store = _three_rects_store(global_key=(0, 1))
    _write_selection(store, [0, 2])
    assert store.get_panel(ALIGN_PANEL, "key_object_path") is None
    assert store.get("align_key_object_path") is None


def test_group_at_the_keys_path_clears_the_key():
    store = _three_rects_store(key=(0, 0))
    _dispatch_align(store, "group")
    assert [tuple(es.path) for es in store._held_model().document.selection] == [(0, 0)]
    assert store.get_panel(ALIGN_PANEL, "key_object_path") is None


def test_reselecting_a_cleared_key_does_not_restore_it():
    store = _three_rects_store()
    _write_selection(store, [0, 2])
    _write_selection(store, [0, 1, 2])
    assert store.get_panel(ALIGN_PANEL, "key_object_path") is None
    assert store.get("align_key_object_path") is None


def test_a_global_only_key_is_cleared_too():
    store = _three_rects_store(key=None, global_key=(0, 1))
    _write_selection(store, [0, 2])
    assert store.get_panel(ALIGN_PANEL, "key_object_path") is None
    assert store.get("align_key_object_path") is None


def test_an_undo_that_leaves_the_key_out_clears_it():
    store = _three_rects_store(key=None)
    _write_selection(store, [0, 2])
    model = store._held_model()
    sel = Selection.of([ElementSelection.all((0, i)) for i in [0, 1, 2]])
    model.edit_document(dataclasses.replace(model.document, selection=sel))
    store.set_panel(ALIGN_PANEL, "key_object_path", {"__path__": [0, 1]})
    model.undo()
    assert [tuple(es.path) for es in model.document.selection] == [(0, 0), (0, 2)]
    assert store.get_panel(ALIGN_PANEL, "key_object_path") is None


def test_a_key_designated_after_a_clear_is_judged_against_the_last_write():
    store = _three_rects_store()
    _write_selection(store, [0, 2])
    _move_child(store, 1, 5.0)
    store.set_panel(ALIGN_PANEL, "key_object_path", {"__path__": [0, 1]})
    _write_selection(store, [0, 1, 2])
    assert store.get_panel(ALIGN_PANEL, "key_object_path") == {"__path__": [0, 1]}


def test_a_selection_change_written_to_the_store_dict_keeps_the_key():
    store = _three_rects_store()
    store._document["selection"] = [
        es for es in store._document["selection"] if es.get("path") != [0, 0]
    ]
    model = store._held_model()
    assert [tuple(es.path) for es in model.document.selection] == [(0, 1), (0, 2)]
    assert store.get_panel(ALIGN_PANEL, "key_object_path") == {"__path__": [0, 1]}
