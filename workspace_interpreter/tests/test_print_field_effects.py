"""The eight `doc.set_*_field` effects in the reference (STATUS-jas row 383).

Document Setup and Print write their fields through eight effects, 149
shipped uses (`print_dialog_done`, `document_setup_ok`, the page toggles).
The reference had NO arm for any of them, so every one ran as nothing,
silently until row 380 named it. The op layer has had all eight ops all along
(`jas/document/op_apply.py`), and Rust's engine runs each as one
(`effects::print_field_op`: the YAML key's op verb, the `field`, the `value`
EVALUATED to a literal, and `index` for an ink). The reference now does the
same through `StateStore.apply_op`.
"""

import json
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

ROOT = pathlib.Path(__file__).resolve().parents[2]

FAMILIES = [
    "doc.set_print_preferences_field", "doc.set_marks_and_bleed_field", "doc.set_output_field",
    "doc.set_output_ink_field", "doc.set_graphics_field", "doc.set_color_management_field",
    "doc.set_document_setup_field", "doc.set_advanced_field",
]


def _store() -> StateStore:
    _op_layer_on_path()
    from geometry.svg import svg_to_document
    from geometry.test_json import document_to_test_json
    text = (ROOT / "test_fixtures" / "svg" / "two_rects.svg").read_text(encoding="utf-8")
    return StateStore(document=json.loads(document_to_test_json(svg_to_document(text))))


def _model(store: StateStore):
    model = store._held_model()
    if model.in_txn:
        model.commit_txn()
    return model


def test_a_document_setup_field_is_written():
    store = _store()
    run_effects([{"doc.set_document_setup_field": {"field": "bleed_top", "value": "12"}}], {}, store)
    assert store._document["document_setup"]["bleed_top"] == 12.0


def test_the_value_is_an_expression_in_the_action_scope():
    """`value` is evaluated, as the engine's `print_field_op` does: here a
    `param.*` the dialog's OK passes."""
    store = _store()
    run_effects([{"doc.set_document_setup_field": {"field": "bleed_left", "value": "param.b"}}],
                {"param": {"b": 9}}, store)
    assert store._document["document_setup"]["bleed_left"] == 9.0


def test_an_output_ink_field_takes_its_index():
    store = _store()
    before = _model(store).document.print_preferences.output.inks[1].print
    run_effects([{"doc.set_output_ink_field": {"index": 1, "field": "print", "value": "not true"}}], {}, store)
    inks = _model(store).document.print_preferences.output.inks
    assert inks[1].print is False and before is not False, (before, inks[1].print)


@pytest.mark.parametrize("family", FAMILIES)
def test_every_family_is_run_not_named(family):
    """Each of the eight reaches an arm: no `unknown_effect` for it."""
    d: list = []
    spec = {"field": "x", "value": "1"}
    if family == "doc.set_output_ink_field":
        spec["index"] = 0
    run_effects([{family: spec}], {}, _store(), diagnostics=d)
    assert [x["key"] for x in d if x.get("reason") == "unknown_effect"] == []
