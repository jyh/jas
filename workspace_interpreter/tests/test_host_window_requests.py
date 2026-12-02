"""The two window requests the HOST carries out: `app.close_window` and
`app.save_all_then_close` (STATUS-jas row 374).

The interpreter owns no window and saves no file, so each effect is a REQUEST,
recorded on the store for the host to act on, as `open_menu` records
`pending_menu`. Until this, the `close_window` and `save_all_then_close`
actions were `log` only: the behaviour lived in prose and in each port's
action-name match, so no check could take its expectation from the spec.

The two requests are distinct on purpose. `app.save_all_then_close` never sets
the close request: a host that closed on it before saving would lose the edits
(actions.yaml, `save_all_then_close`).

The second half drives the SHIPPED workspace (`workspace.json`): the two
actions, Quit on an unmodified document, and the Save Changes window's four
buttons. Row for row with Rust's engine reply (`close_window`,
`save_all_then_close`) and JasSwift's `HostWindow` seam, through the shared
dialog-action corpus.
"""

import json
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

WORKSPACE = json.loads(
    (pathlib.Path(__file__).resolve().parents[2] / "workspace" / "workspace.json").read_text(encoding="utf-8"))
ACTIONS = WORKSPACE["actions"]
DIALOGS = WORKSPACE["dialogs"]


def _run(*effects):
    store = StateStore()
    run_effects(list(effects), {}, store)
    return store


def _requests(store):
    return (store.pending_close_window, store.pending_save_all_then_close)


# ── the two effects ─────────────────────────────────────────────────────


def test_a_new_store_holds_no_window_request():
    assert _requests(StateStore()) == (False, False)


@pytest.mark.parametrize("form", ["app.close_window", {"app.close_window": {}},
                                  {"app.close_window": None}])
def test_close_window_records_the_close_request_only(form):
    assert _requests(_run(form)) == (True, False)


@pytest.mark.parametrize("form", ["app.save_all_then_close", {"app.save_all_then_close": {}},
                                  {"app.save_all_then_close": None}])
def test_save_all_then_close_never_records_the_bare_close(form):
    assert _requests(_run(form)) == (False, True)


def test_the_requests_are_recorded_and_never_cleared_by_a_later_effect():
    store = _run("app.close_window", {"set": {"x": 1}})
    assert _requests(store) == (True, False)


def test_a_log_effect_records_no_request():
    # The control: the old form of both actions recorded nothing at all.
    assert _requests(_run({"log": "close_window"}, {"log": "save_all_then_close"})) == (False, False)


# ── the shipped actions ─────────────────────────────────────────────────


def _dispatch(action, ctx=None, store=None):
    store = store or StateStore()
    run_effects([{"dispatch": action}], ctx or {}, store, actions=ACTIONS, dialogs=DIALOGS)
    return store


def test_the_close_window_action_asks_the_host_to_close():
    assert _requests(_dispatch("close_window")) == (True, False)


def test_the_save_all_then_close_action_asks_for_the_saves_then_the_close():
    assert _requests(_dispatch("save_all_then_close")) == (False, True)


def test_quit_on_an_unmodified_document_closes_without_asking():
    store = _dispatch("quit", {"active_document": {"any_modified": False}})
    assert store.get_dialog_id() is None
    assert _requests(store) == (True, False)


def _button(dialog_id, label):
    """The button labelled `label` in the dialog's content."""
    def walk(node):
        if isinstance(node, dict):
            if node.get("type") == "button" and node.get("label") == label:
                return node
            for v in node.values():
                hit = walk(v)
                if hit:
                    return hit
        elif isinstance(node, list):
            for v in node:
                hit = walk(v)
                if hit:
                    return hit
        return None
    found = walk(DIALOGS[dialog_id]["content"])
    assert found is not None, f"{dialog_id} has no button {label!r}"
    return found


def _quit_on_a_modified_document():
    store = _dispatch("quit", {"active_document": {"any_modified": True}})
    assert store.get_dialog_id() == "save_changes_window", "Quit asks first"
    assert _requests(store) == (False, False), "nothing is asked of the host before the answer"
    return store


@pytest.mark.parametrize("label, want", [
    ("Don't Save", (True, False)),
    ("Save All", (False, True)),
    ("Cancel", (False, False)),
])
def test_the_save_changes_window_answers(label, want):
    store = _quit_on_a_modified_document()
    _dispatch(_button("save_changes_window", label)["action"], store=store)
    assert store.get_dialog_id() is None, "every answer closes the dialog"
    assert _requests(store) == want, label
