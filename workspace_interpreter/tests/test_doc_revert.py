"""File > Revert as a declared effect: `doc.revert` (STATUS-jas row 374).

Until this, `revert` was `log` only: each port reverted NATIVELY BY NAME (Rust's
engine matched the action name, the web menu called `apply_revert`, the Mac menu
read the file and called `MenuActions.applyRevert`), so no check could take its
expectation from the spec and the O78 census binned it UNDERSPECIFIED.

THE ONE LAW (actions.yaml `revert`): if the document is modified AND the host
holds a saved version, the document becomes exactly what OPENING that version
gives, as ONE undoable step, and reads clean; otherwise nothing changes.

The interpreter reads no file. The HOST holds the saved version and tells the
store what it opens to (`StateStore.hold_saved_document`, at an open and at a
save); the bytes and the open path are the host's (Rust `open_svg_document`,
Swift `documentForOpen`). The shared corpus `test_fixtures/dialog_actions/
revert.json` is read here too, against the same goldens Rust and Swift match.
"""

import json
import os
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "test_fixtures"
WORKSPACE = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))
ACTIONS = WORKSPACE["actions"]
DIALOGS = WORKSPACE["dialogs"]


def _opened(name: str) -> dict:
    """The test JSON of the setup file, decoded. For the files used here the
    decode IS the open: each declares its own page, so the open path adds none."""
    _op_layer_on_path()
    from geometry.svg import svg_to_document
    from geometry.test_json import document_to_test_json
    text = (FIXTURES / "svg" / name).read_text(encoding="utf-8")
    return json.loads(document_to_test_json(svg_to_document(text)))


def _canon(d: dict) -> str:
    return json.dumps(d, sort_keys=True)


def _bridged(d: dict) -> str:
    """The CANONICAL test JSON of a store dict, through the op bridge: what the
    apps' runners print and the goldens pin. The store's own dict carries the
    `artboard_options` defaults, which canonical test JSON omits."""
    _op_layer_on_path()
    from geometry.test_json import document_to_test_json, test_json_to_document
    return document_to_test_json(test_json_to_document(json.dumps(d)))


def _dispatch(store: StateStore, action: str) -> None:
    run_effects([{"dispatch": action}], {}, store, actions=ACTIONS, dialogs=DIALOGS)


def _edited(name="preservation_artboard_attrs.svg", saved=True):
    """A store on the file, the host holding it as the saved version (when
    `saved`), then one edit: Select All, Hide Selection."""
    store = StateStore(document=_opened(name))
    if saved:
        store.hold_saved_document(_opened(name))
    _dispatch(store, "select_all")
    _dispatch(store, "hide_selection")
    return store


def _modified(store: StateStore) -> bool:
    """Whether the held Model reads modified. The layer keeps the last op's
    transaction OPEN, and the cursor moves at a commit, so it is committed
    first: an edit the layer has not yet journaled is still an edit."""
    model = store._held_model()
    if model.in_txn:
        model.commit_txn()
    return model.is_modified


# ── the effect ──────────────────────────────────────────────────────────


def test_a_new_store_holds_no_saved_document():
    assert StateStore().saved_document is None


def test_the_revert_action_runs_the_declared_effect():
    assert ACTIONS["revert"]["effects"] == ["doc.revert"]


@pytest.mark.parametrize("form", ["doc.revert", {"doc.revert": {}}, {"doc.revert": None}])
def test_revert_returns_to_the_saved_document_as_one_undoable_step(form):
    store = _edited()
    edited = _canon(store._document)
    opened = _bridged(_opened("preservation_artboard_attrs.svg"))
    assert _bridged(store._document) != opened, "the control: the hide is an edit"
    run_effects([form], {}, store)
    assert _bridged(store._document) == opened
    assert not _modified(store), "a reverted document is clean"
    store.apply_op({"op": "undo"})
    assert _canon(store._document) == edited, "ONE undo takes the revert back"
    assert _modified(store), "and the edit is unsaved again"


def test_the_edit_before_a_revert_is_its_own_undo_step():
    # The reference keeps a transaction OPEN between ops, so the hide is not yet
    # journaled when the revert runs. The revert commits it first: were it
    # joined, the document would read unmodified before the revert and nothing
    # would run, or one undo would take back the hide AND the revert.
    store = _edited()
    edited = _canon(store._document)
    assert store._held_model().in_txn, "the control: the hide's transaction is still open"
    run_effects(["doc.revert"], {}, store)
    assert _bridged(store._document) == _bridged(_opened("preservation_artboard_attrs.svg")), \
        "the revert RAN: joined, the document would have read unmodified"
    store.apply_op({"op": "undo"})
    assert _canon(store._document) == edited, "the first undo takes back the revert only"
    store.apply_op({"op": "undo"})
    selected = {**_opened("preservation_artboard_attrs.svg"),
                "selection": [{"kind": "all", "path": [0, 0]}, {"kind": "all", "path": [0, 1]}]}
    assert _bridged(store._document) == _bridged(selected), \
        "two undos: the revert, then the hide (back to Select All's selection)"


def test_a_yaml_write_between_ops_is_an_edit_a_revert_takes_back():
    store = StateStore(document=_opened("preservation_artboard_attrs.svg"))
    store.hold_saved_document(_opened("preservation_artboard_attrs.svg"))
    store._document["layers"][0]["name"] = "Renamed"
    run_effects(["doc.revert"], {}, store)
    assert store._document["layers"][0]["name"] == "Artboard Layer"
    assert not _modified(store)


def test_an_unmodified_document_reverts_to_nothing():
    store = StateStore(document=_opened("preservation_artboard_attrs.svg"))
    store.hold_saved_document(_opened("preservation_artboard_attrs.svg"))
    before = _canon(store._document)
    run_effects(["doc.revert"], {}, store)
    assert _canon(store._document) == before
    assert not store._held_model().can_undo, "no step was taken"


def test_a_document_never_saved_reverts_to_nothing():
    store = _edited(saved=False)
    before = _canon(store._document)
    run_effects(["doc.revert"], {}, store)
    assert _canon(store._document) == before
    assert _modified(store), "the edit is still unsaved"


def test_a_save_moves_what_revert_returns_to():
    store = _edited()
    saved = _canon(store._document)
    store.hold_saved_document(json.loads(saved))
    assert not _modified(store), "a save leaves the document clean"
    _dispatch(store, "show_all")
    assert _canon(store._document) != saved, "the control: Show All is an edit"
    run_effects(["doc.revert"], {}, store)
    assert _canon(store._document) == saved, "the save, not the open"


def test_hold_saved_document_keeps_its_own_copy():
    store = StateStore(document=_opened("preservation_artboard_attrs.svg"))
    held = _opened("preservation_artboard_attrs.svg")
    store.hold_saved_document(held)
    held["layers"] = []
    assert store.saved_document["layers"], "a caller's later write does not reach the held copy"


# ── the shared corpus ───────────────────────────────────────────────────


def _corpus():
    with open(FIXTURES / "dialog_actions" / "revert.json", encoding="utf-8") as f:
        return json.load(f)


def test_the_corpus_holds_the_four_cases():
    names = [c["name"] for c in _corpus()]
    assert len(names) >= 4, names
    assert any("host_saved_svg" not in c for c in _corpus()), "the control: a never-saved case"


@pytest.mark.parametrize("case", _corpus(), ids=lambda c: c["name"])
def test_the_reference_matches_the_corpus(case):
    store = StateStore(document=_opened(case["setup_svg"]))
    if "host_saved_svg" in case:
        store.hold_saved_document(_opened(case["host_saved_svg"]))
    for step in case["actions"]:
        _dispatch(store, step["action"])
    golden = (FIXTURES / "dialog_actions" / case["expected_json"]).read_text(encoding="utf-8").strip()
    assert _bridged(store._document) == golden, case["name"]
    assert _modified(store) == case["expected_is_modified"], case["name"]
    assert store._held_model().can_undo == case["expected_can_undo"], case["name"]
