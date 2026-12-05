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


def test_page_isolated_blending_field_is_written():
    """`doc.set_document_setup_field` with `page_isolated_blending` and `"true"`
    writes `document_setup.page_isolated_blending` true on the store."""
    store = _store()
    run_effects(
        [{"doc.set_document_setup_field": {"field": "page_isolated_blending", "value": "true"}}],
        {},
        store,
    )
    assert store._document["document_setup"]["page_isolated_blending"] is True


def test_page_knockout_group_field_is_written():
    store = _store()
    run_effects(
        [{"doc.set_document_setup_field": {"field": "page_knockout_group", "value": "true"}}],
        {},
        store,
    )
    assert store._document["document_setup"]["page_knockout_group"] is True


def test_active_document_view_document_setup_without_document():
    """`runtime_contexts.yaml`: `active_document.document_setup` is `{}` when
    no document is open."""
    store = StateStore()
    assert store._active_document_view()["document_setup"] == {}


def test_active_document_view_document_setup_defaults_and_toggle_round_trip():
    """`active_document.document_setup` exposes all fifteen fields with
    `DocumentSetup()` defaults when omitted, and toggling each page flag twice
    turns it on then back off (clearing the flag in test JSON)."""
    _op_layer_on_path()
    from geometry.test_json import document_to_test_json

    store = _store()
    ds = store._active_document_view()["document_setup"]
    assert ds == {
        "bleed_top": 0.0,
        "bleed_right": 0.0,
        "bleed_bottom": 0.0,
        "bleed_left": 0.0,
        "bleed_uniform": True,
        "show_images_outline": False,
        "highlight_substituted_glyphs": False,
        "page_isolated_blending": False,
        "page_knockout_group": False,
        "grid_size": 72.0,
        "grid_color": "#cccccc",
        "paper_color": "#ffffff",
        "simulate_colored_paper": False,
        "transparency_flattener_preset": "medium_resolution",
        "discard_white_overprint": False,
    }

    for flag in ("page_isolated_blending", "page_knockout_group"):
        eff = [{
            "doc.set_document_setup_field": {
                "field": flag,
                "value": f"not active_document.document_setup.{flag}",
            }
        }]
        run_effects(eff, {}, store)
        assert store._active_document_view()["document_setup"][flag] is True
        assert f'"{flag}":true' in document_to_test_json(_model(store).document)

        run_effects(eff, {}, store)
        assert store._active_document_view()["document_setup"][flag] is False
        off_json = document_to_test_json(_model(store).document)
        assert '"document_setup"' not in off_json, off_json
        assert flag not in off_json, off_json


def test_page_flags_test_json_written_only_when_true_and_round_trip():
    """Mirrors Rust `geometry::test_json::tests::the_page_flags_are_written_only_when_true_and_read_back`."""
    _op_layer_on_path()
    from document.document import Document
    from document.document_setup import DocumentSetup
    from geometry.test_json import document_to_test_json, test_json_to_document

    base = DocumentSetup(bleed_top=9.0)
    assert base.page_isolated_blending is False
    assert base.page_knockout_group is False

    plain = document_to_test_json(Document(document_setup=base))
    assert "page_isolated_blending" not in plain, plain
    assert "page_knockout_group" not in plain, plain
    back = test_json_to_document(plain)
    assert back.document_setup.page_isolated_blending is False
    assert back.document_setup.page_knockout_group is False

    for iso, ko in ((True, False), (False, True), (True, True)):
        setup = DocumentSetup(
            bleed_top=9.0,
            page_isolated_blending=iso,
            page_knockout_group=ko,
        )
        encoded = document_to_test_json(Document(document_setup=setup))
        assert ('"page_isolated_blending":true' in encoded) is iso, encoded
        assert ('"page_knockout_group":true' in encoded) is ko, encoded
        assert test_json_to_document(encoded).document_setup == setup


def test_page_flags_svg_written_only_when_true_and_round_trip():
    """Mirrors Rust `geometry::svg::tests::the_page_flags_round_trip_through_svg_and_are_absent_by_default`."""
    _op_layer_on_path()
    from document.document import Document
    from document.document_setup import DocumentSetup
    from geometry.element import Layer
    from geometry.svg import document_to_svg, svg_to_document

    base = DocumentSetup(bleed_top=9.0)
    plain = document_to_svg(Document(layers=(Layer(),), document_setup=base))
    assert "<jas:document-setup" in plain, plain
    assert "page-isolated-blending" not in plain, plain
    assert "page-knockout-group" not in plain, plain

    for iso, ko in ((True, False), (False, True), (True, True)):
        setup = DocumentSetup(
            bleed_top=9.0,
            page_isolated_blending=iso,
            page_knockout_group=ko,
        )
        svg = document_to_svg(Document(layers=(Layer(),), document_setup=setup))
        assert ('page-isolated-blending="true"' in svg) is iso, svg
        assert ('page-knockout-group="true"' in svg) is ko, svg
        assert svg_to_document(svg).document_setup == setup
