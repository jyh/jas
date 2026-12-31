"""Brush Options confirm (`brush.options_confirm`) law (reference arm).

Runs the shared cross-language corpus ``test_fixtures/brush_confirm/cases.json``
against ``workspace_interpreter.effects.run_effects`` — the same fixture Rust's
``interpreter::effects::tests::brush_options_confirm_corpus`` runs.
"""

from __future__ import annotations

import copy
import dataclasses
import json
import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

FIXTURE = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "brush_confirm",
    "cases.json",
)


def _load_corpus() -> dict:
    with open(FIXTURE, encoding="utf-8") as f:
        return json.load(f)


def _canonical(value) -> str:
    return json.dumps(value, sort_keys=True)


def test_brush_options_confirm_corpus():
    from document.document import ElementSelection
    from geometry.svg import svg_to_document
    from geometry.test_json import document_to_test_json
    from workspace_interpreter.effects import run_effects
    from workspace_interpreter.state_store import StateStore

    corpus = _load_corpus()
    setup_svg = corpus["setup_svg"]
    shared_libs = corpus["libraries"]
    cases = corpus["cases"]
    assert len(cases) >= 18, f"expected at least 18 cases, got {len(cases)}"

    # Setup precondition: layer 0 holds [path, line, rect] and no text element.
    setup_doc = svg_to_document(setup_svg)
    setup_json = json.loads(document_to_test_json(setup_doc))
    setup_types = [c["type"] for c in setup_json["layers"][0]["children"]]
    assert setup_types == ["path", "line", "rect"], (
        f"brush_confirm setup does not load as [path, line, rect]: {setup_types}"
    )

    for tc in cases:
        name = tc["name"]
        libs = copy.deepcopy(tc["libraries"] if "libraries" in tc else shared_libs)
        state = copy.deepcopy(tc["state"])
        params = copy.deepcopy(tc["params"])
        has_doc = tc.get("document", True)

        if has_doc:
            doc = svg_to_document(setup_svg)
            select = tc.get("select", [])
            sel = frozenset(ElementSelection.all((0, i)) for i in select)
            doc = dataclasses.replace(doc, selection=sel)
            store = StateStore(document=json.loads(document_to_test_json(doc)))
        else:
            store = StateStore()

        store.set_data({"brush_libraries": libs})
        store.init_dialog("brush_options", state, params)

        diagnostics: list = []
        run_effects([{"brush.options_confirm": {}}], {}, store, diagnostics=diagnostics)

        unknown = [d for d in diagnostics if d.get("reason") == "unknown_effect"]
        assert not unknown, f"case {name}: emitted unknown_effect diagnostic: {unknown}"

        actual_libs = store.get_data_path("brush_libraries")
        assert _canonical(actual_libs) == _canonical(tc["expected_libraries"]), (
            f"case {name}: libraries mismatch:\n"
            f"  actual:   {_canonical(actual_libs)}\n"
            f"  expected: {_canonical(tc['expected_libraries'])}"
        )

        if has_doc:
            doc_out = store.document()
            assert doc_out is not None, f"case {name}: document vanished"
            actual_children = [
                {
                    "type": child["type"],
                    "stroke_brush_overrides": child.get("stroke_brush_overrides"),
                }
                for child in doc_out["layers"][0]["children"]
            ]
            assert _canonical(actual_children) == _canonical(tc["expected_children"]), (
                f"case {name}: children mismatch:\n"
                f"  actual:   {_canonical(actual_children)}\n"
                f"  expected: {_canonical(tc['expected_children'])}"
            )


def _brush_store():
    from workspace_interpreter.state_store import StateStore

    store = StateStore({"stroke_brush": "lib/a", "stroke_brush_overrides": '{"size":9}'}, document={"layers": []})
    store.set_data_path("brush_libraries", {"lib": {"name": "Lib", "brushes": [
        {"slug": "a", "name": "A", "type": "calligraphic"}, {"slug": "b", "name": "B", "type": "calligraphic"}]}})
    store.init_panel("brushes_panel_content", {"selected_library": "other", "selected_brushes": ["a"]})
    return store


def test_a_new_brush_is_the_selected_one():
    from workspace_interpreter.effects import run_effects

    store = _brush_store()
    store.init_dialog("brush_options", {"brush_name": "Wide Nib", "brush_type": "calligraphic"},
                      params={"mode": "create", "library": "lib"})
    run_effects([{"brush.options_confirm": {}}], {}, store)
    assert store.get_panel("brushes", "selected_brushes") == ["wide_nib"]
    assert store.get_panel("brushes", "selected_library") == "lib"


def test_a_deleted_brush_is_no_longer_the_brush_for_new_strokes():
    from workspace_interpreter.effects import run_effects

    def delete(slug):
        store = _brush_store()
        run_effects([{"brush.delete_selected": {"library": "'lib'", "slugs": f"['{slug}']"}}], {}, store)
        return store.get("stroke_brush"), store.get("stroke_brush_overrides")

    assert delete("a") == (None, None)
    assert delete("b") == ("lib/a", '{"size":9}')


if __name__ == "__main__":
    test_brush_options_confirm_corpus()
    print("PASS test_brush_options_confirm_corpus")
