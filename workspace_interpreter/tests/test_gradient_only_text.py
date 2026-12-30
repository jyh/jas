"""PANELS.md, Gradient: while nothing but texts is selected, alone or in groups,
the type buttons, the fields and the tiles are disabled.

The cases are those of Rust's
`the_gradient_controls_are_disabled_while_only_texts_are_selected`."""

import json
import os

import pytest

from workspace_interpreter.expr import evaluate
from workspace_interpreter.state_store import StateStore
from workspace_interpreter.tests.store_docs import Group, Layer, Rect, store_doc
from geometry.element import Text, TextPath  # noqa: E402  (store_docs puts it on the path)

_BUNDLE = os.path.join(os.path.dirname(__file__), "..", "..", "workspace", "workspace.json")
_IDS = {"grad_linear_button", "grad_radial_button", "grad_angle_combo", "grad_aspect_combo",
        "grad_method_dropdown", "grad_dither_checkbox", "grad_stop_opacity_combo", "grad_stop_location_combo"}

T = Text(x=0.0, y=20.0, content="T")
P = TextPath(content="P")
R = Rect(x=0.0, y=0.0, width=9.0, height=9.0)


def _nodes(v):
    if isinstance(v, list):
        return [n for c in v for n in _nodes(c)]
    if not isinstance(v, dict):
        return []
    own = v.get("type") == "gradient_tile" or v.get("id") in _IDS
    return ([v] if own else []) + [n for c in v.values() for n in _nodes(c)]


def _widgets():
    with open(_BUNDLE, encoding="utf-8") as f:
        return _nodes(json.load(f)["panels"]["gradient_panel_content"])


@pytest.mark.parametrize("children,selected,only", [
    ([T], [0], True),
    ([P], [0], True),
    ([T, P], [0, 1], True),
    ([Group(children=(T, Group(children=(P,))))], [0], True),
    ([T, R], [0, 1], False),
    ([Group(children=(T, R))], [0], False),
    ([T, R], [1], False),
    ([T], [], False),
])
def test_the_gradient_controls_are_disabled_while_only_texts_are_selected(children, selected, only):
    store = StateStore(document=store_doc(Layer(name="L", children=tuple(children)),
                                          selected=[[0, i] for i in selected]))
    scope = {"active_document": store.eval_context()["active_document"], "panel": {"selected_stop_index": 0}}
    widgets = _widgets()
    assert len(widgets) == 9
    for w in widgets:
        assert evaluate(w["bind"]["disabled"], scope).to_bool() is only, w.get("id")


def test_without_a_document_nothing_is_selected():
    assert StateStore().eval_context()["active_document"]["selection_is_only_text"] is False
