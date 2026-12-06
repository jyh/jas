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


def _extract_rust_json_object_keys(source: str, anchor: str) -> set[str]:
    """Extract the top-level `"key":` names from the `{ ... }` object block
    immediately following ``anchor`` in ``document_views.rs``."""
    import re

    pos = source.index(anchor)
    open_idx = source.index("{", pos + len(anchor) - (1 if anchor.endswith("{") else 0))
    depth = 0
    in_str = False
    esc = False
    end_idx = None
    for i in range(open_idx, len(source)):
        ch = source[i]
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                end_idx = i
                break
    assert end_idx is not None, f"unclosed block after {anchor!r}"
    # Walk depth-1 entries inside the block so nested blocks don't leak keys.
    body = source[open_idx + 1 : end_idx]
    top_lines: list[str] = []
    d = 0
    for line in body.splitlines():
        if d == 0:
            top_lines.append(line)
        d += line.count("{") - line.count("}")
    return set(re.findall(r'^\s*"([a-z0-9_]+)"\s*:', "\n".join(top_lines), re.MULTILINE))


def _key_tree(obj):
    """Canonical nested key tree of a dict/list structure (maps dict -> {k: tree},
    list -> [tree of each element], scalar -> None)."""
    if isinstance(obj, dict):
        return {k: _key_tree(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_key_tree(v) for v in obj]
    return None


def _rust_print_preferences_key_tree() -> dict:
    """Build the expected ``active_document.print_preferences`` key tree directly
    from Rust's ``jas_dioxus/src/interpreter/document_views.rs``."""
    src = (ROOT / "jas_dioxus" / "src" / "interpreter" / "document_views.rs").read_text(
        encoding="utf-8"
    )
    top_keys = _extract_rust_json_object_keys(src, '"print_preferences": {')
    sub_anchors = {
        "marks_and_bleed": "fn marks_and_bleed_view(",
        "output": "fn output_view(",
        "graphics": "fn graphics_view(",
        "color_management": "fn color_management_view(",
        "advanced": "fn advanced_view(",
    }
    ink_anchor = "fn ink_override_view("
    ink_pos = src.index(ink_anchor)
    ink_keys = _extract_rust_json_object_keys(src[ink_pos:], "serde_json::json!({")

    tree: dict = {k: None for k in top_keys}
    for sub_name, fn_anchor in sub_anchors.items():
        assert sub_name in tree, f"Rust print_preferences missing {sub_name}"
        fn_pos = src.index(fn_anchor)
        sub_keys = _extract_rust_json_object_keys(src[fn_pos:], "serde_json::json!({")
        sub_tree: dict = {k: None for k in sub_keys}
        if sub_name == "output":
            assert "inks" in sub_tree
            sub_tree["inks"] = {k: None for k in ink_keys}
        tree[sub_name] = sub_tree
    return tree


def test_print_preferences_declared_in_runtime_contexts():
    """`workspace/runtime_contexts.yaml` declares `active_document.print_preferences`
    beside `document_setup` with default `{}` and type `object`."""
    import yaml

    ad = yaml.safe_load(
        (ROOT / "workspace" / "runtime_contexts.yaml").read_text(encoding="utf-8")
    )["runtime_contexts"]["active_document"]
    assert ad["defaults"]["print_preferences"] == {}
    prop = ad["properties"]["print_preferences"]
    assert prop["type"] == "object"
    assert isinstance(prop.get("description"), str) and prop["description"].strip()


def test_active_document_view_print_preferences_without_document():
    """`runtime_contexts.yaml`: `active_document.print_preferences` is `{}` when
    no document is open."""
    store = StateStore()
    assert store._active_document_view()["print_preferences"] == {}


def test_active_document_view_print_preferences_key_tree_and_defaults_match_rust():
    """`active_document.print_preferences` exposes every field and nested record
    key-for-key and level-for-level as Rust's `document_views.rs`, with enums as
    their canonical strings and `PrintPreferences()` defaults when omitted."""
    store = _store()
    pp = store._active_document_view()["print_preferences"]

    # Compare the full nested key tree against Rust's `document_views.rs`.
    rust_tree = _rust_print_preferences_key_tree()
    py_tree = _key_tree(pp)
    assert isinstance(py_tree["output"]["inks"], list) and len(py_tree["output"]["inks"]) == 4
    # Normalize the homogeneous ink-row list to its row key tree for comparison.
    for row_tree in py_tree["output"]["inks"]:
        assert row_tree == rust_tree["output"]["inks"]
    py_tree["output"]["inks"] = py_tree["output"]["inks"][0]
    assert py_tree == rust_tree

    # Pin all defaults (top-level + five sub-records + four CMYK ink rows).
    assert pp == {
        "preset_name": "[Default]",
        "printer_name": None,
        "copies": 1,
        "collate": False,
        "reverse_order": False,
        "artboard_range_mode": "all",
        "artboard_range": "",
        "ignore_artboards": False,
        "skip_blank_artboards": False,
        "media_size": "defined_by_driver",
        "media_width": 612.0,
        "media_height": 792.0,
        "orientation": "portrait",
        "auto_rotate": True,
        "transverse": False,
        "print_layers": "visible_printable",
        "placement_x": 0.0,
        "placement_y": 0.0,
        "scaling_mode": "do_not_scale",
        "custom_scale": 100.0,
        "tile_overlap_h": 0.0,
        "tile_overlap_v": 0.0,
        "tile_range": "",
        "marks_and_bleed": {
            "all_printer_marks": False,
            "trim_marks": False,
            "registration_marks": False,
            "color_bars": False,
            "page_information": False,
            "printer_mark_type": "roman",
            "trim_mark_weight": 0.25,
            "mark_offset": 6.0,
            "use_document_bleed": True,
            "bleed_top": 0.0,
            "bleed_right": 0.0,
            "bleed_bottom": 0.0,
            "bleed_left": 0.0,
        },
        "output": {
            "mode": "composite",
            "emulsion": "up_right",
            "image_polarity": "positive",
            "printer_resolution": "75 lpi / 600 dpi",
            "convert_spot_to_process": False,
            "overprint_black": False,
            "inks": [
                {"name": "Process Cyan", "print": True, "frequency": 75.0, "angle": 105.0, "dot_shape": "round"},
                {"name": "Process Magenta", "print": True, "frequency": 75.0, "angle": 75.0, "dot_shape": "round"},
                {"name": "Process Yellow", "print": True, "frequency": 75.0, "angle": 90.0, "dot_shape": "round"},
                {"name": "Process Black", "print": True, "frequency": 75.0, "angle": 45.0, "dot_shape": "round"},
            ],
        },
        "graphics": {
            "flatness": 1.0,
            "font_download": "subset",
            "postscript_level": "level_3",
            "data_format": "binary",
            "compatible_gradient_printing": False,
            "raster_effects_resolution": 300.0,
        },
        "color_management": {
            "document_profile": "sRGB IEC61966-2.1",
            "color_handling": "let_app_determine",
            "printer_profile": "",
            "rendering_intent": "relative_colorimetric",
            "preserve_rgb_numbers": False,
        },
        "advanced": {
            "print_as_bitmap": False,
            "overprint_flattener_preset": "medium_resolution",
        },
    }


def test_active_document_view_print_preferences_reflects_edits_and_partial_store():
    """Edits across top-level fields and all five sub-records (including inks)
    surface through `active_document.print_preferences`, and a partial store
    dict fills omitted fields from `PrintPreferences()` defaults."""
    store = _store()
    run_effects(
        [
            {"doc.set_print_preferences_field": {"field": "copies", "value": "4"}},
            {"doc.set_print_preferences_field": {"field": "orientation", "value": '"landscape"'}},
            {"doc.set_print_preferences_field": {"field": "printer_name", "value": '"Studio Printer"'}},
            {"doc.set_marks_and_bleed_field": {"field": "trim_marks", "value": "true"}},
            {"doc.set_marks_and_bleed_field": {"field": "printer_mark_type", "value": '"japanese"'}},
            {"doc.set_output_field": {"field": "mode", "value": '"separations"'}},
            {"doc.set_output_ink_field": {"index": 1, "field": "print", "value": "false"}},
            {"doc.set_output_ink_field": {"index": 1, "field": "dot_shape", "value": '"diamond"'}},
            {"doc.set_graphics_field": {"field": "postscript_level", "value": '"level_2"'}},
            {"doc.set_color_management_field": {"field": "rendering_intent", "value": '"perceptual"'}},
            {"doc.set_advanced_field": {"field": "print_as_bitmap", "value": "true"}},
        ],
        {},
        store,
    )
    pp = store._active_document_view()["print_preferences"]
    assert pp["copies"] == 4
    assert pp["orientation"] == "landscape"
    assert pp["printer_name"] == "Studio Printer"
    assert pp["marks_and_bleed"]["trim_marks"] is True
    assert pp["marks_and_bleed"]["printer_mark_type"] == "japanese"
    assert pp["output"]["mode"] == "separations"
    assert pp["output"]["inks"][1]["print"] is False
    assert pp["output"]["inks"][1]["dot_shape"] == "diamond"
    assert pp["graphics"]["postscript_level"] == "level_2"
    assert pp["color_management"]["rendering_intent"] == "perceptual"
    assert pp["advanced"]["print_as_bitmap"] is True

    # Partial store document fills omitted keys from PrintPreferences() defaults.
    partial = StateStore(
        document={"layers": [], "print_preferences": {"copies": 2, "marks_and_bleed": {"bleed_top": 9.0}}}
    )
    ppp = partial._active_document_view()["print_preferences"]
    assert ppp["copies"] == 2
    assert ppp["media_size"] == "defined_by_driver"
    assert ppp["marks_and_bleed"]["bleed_top"] == 9.0
    assert ppp["marks_and_bleed"]["use_document_bleed"] is True
    assert ppp["output"]["mode"] == "composite"
    assert len(ppp["output"]["inks"]) == 4
