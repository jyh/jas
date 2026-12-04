"""Shared action corpus (``test_fixtures/actions/*.json``) against the Python
reference interpreter.

Runs every case in ``ACTION_FIXTURES`` (all non-``*_expected.json`` files under
``test_fixtures/actions/``) through ``workspace_interpreter.effects.run_effects``
with launch defaults, host subscriptions (Stroke, active-colour, Properties),
dispatch-time panel activation, selection-aware colour reads, and deterministic
id minting, then classifies every case into exactly one of four outcomes:

- EXCEPTION: fails the test immediately naming the case.
- UNKNOWN: at least one ``unknown_effect`` diagnostic was recorded; every
  named verb must appear in ``not_run.reference`` of
  ``test_fixtures/unknown_effect/shipped_verbs.json``, and the case is not
  compared further.
- EQUAL: no unknown effect and the post-action document equals the golden.
- DIFFERS: no unknown effect and the post-action document differs from the
  golden; every such ``(file, case_name)`` pair must be listed in
  ``REFERENCE_DIFFERS`` (a two-sided check: unlisted diffs and stale entries
  both fail).

Known limits of this gate:
1. 63 of the 155 EQUAL cases have a golden equal to their untouched setup
   document (dialog openers, panel-state writes), so for them EQUAL says only
   that the document did not change.
2. A listed DIFFERS case is not guarded at all (any further change to its
   output is invisible until the divergence is resolved and the entry removed).
3. Step 6's round trip through ``test_json_to_document`` /
   ``document_to_test_json`` drops keys ``test_json_to_document`` does not
   know, so a field the reference writes under a wrong name reads EQUAL.
"""

from __future__ import annotations

import copy
import dataclasses
import json
import pathlib

from workspace_interpreter.effects import (
    run_effects,
    subscribe_active_color,
    subscribe_properties_panel,
    subscribe_stroke_panel,
)
from workspace_interpreter.loader import panel_state_defaults, state_defaults
from workspace_interpreter.state_store import (
    StateStore,
    _op_layer_on_path,
    panel_content_id,
)

_op_layer_on_path()

from document.artboard import set_test_id_rng
from document.controller import Controller
from document.document import ElementSelection, Selection
from geometry.element import element_fill, element_stroke
from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json, test_json_to_document

ROOT = pathlib.Path(__file__).resolve().parents[2]
ACTIONS_DIR = ROOT / "test_fixtures" / "actions"
SVG_DIR = ROOT / "test_fixtures" / "svg"
SHIPPED_VERBS_PATH = ROOT / "test_fixtures" / "unknown_effect" / "shipped_verbs.json"
W = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))

ACTION_FIXTURES = [
    "align.json",
    "artboard_actions.json",
    "boolean.json",
    "brush_actions.json",
    "color_actions.json",
    "compound_layer_actions.json",
    "concept_param_actions.json",
    "fill_stroke_action_scope.json",
    "fill_stroke_none.json",
    "fill_type_actions.json",
    "group_flatten.json",
    "layer_actions.json",
    "lock_inheritance_actions.json",
    "make_compound_shape.json",
    "menu_object_ops.json",
    "new_artboard.json",
    "new_layer.json",
    "new_symbol.json",
    "nudge_actions.json",
    "options_confirm_actions.json",
    "panel_scope_actions.json",
    "place_concept_instance.json",
    "place_instance.json",
    "promote_concept_actions.json",
    "state_actions.json",
    "stroke_actions.json",
    "stroke_profile_actions.json",
    "symbol_delete_actions.json",
    "toggle_all_layers_lock.json",
    "toggle_all_layers_lock_all_locked.json",
    "toggle_all_layers_outline.json",
    "toggle_all_layers_outline_all_outline.json",
    "toggle_all_layers_visibility.json",
    "toggle_all_layers_visibility_all_invisible.json",
    "transform_options_actions.json",
    "view_state.json",
    "window_actions.json",
]

# Known divergences between the reference interpreter and Rust's action-corpus
# goldens, each to be adjudicated separately (either side may be wrong:
# POLICY.md section 3 makes the reference the golden unless the spec says
# otherwise). Two-sided check: any unlisted DIFFERS fails, and any listed pair
# that becomes EQUAL, UNKNOWN, or nonexistent fails as stale.
REFERENCE_DIFFERS: set[tuple[str, str]] = {
    ("artboard_actions.json", "delete_empty_artboards_all"),
    ("artboard_actions.json", "open_paragraph_hyphenation_shows_the_selections_values_and_blanks_a_difference"),
    ("artboard_actions.json", "open_paragraph_hyphenation_with_nothing_selected_shows_the_defaults"),
    ("artboard_actions.json", "open_paragraph_justification_leaves_a_differing_field_blank"),
    ("artboard_actions.json", "open_paragraph_justification_shows_the_selections_values"),
    ("artboard_actions.json", "open_paragraph_justification_with_nothing_selected_shows_the_defaults"),
    ("artboard_actions.json", "toggle_page_isolated_blending_turns_the_page_flag_on"),
    ("artboard_actions.json", "toggle_page_knockout_group_turns_the_page_flag_on"),
    ("panel_scope_actions.json", "layers_nav_down_moves_to_the_next_row"),
    ("panel_scope_actions.json", "layers_nav_up_moves_to_the_previous_row"),
    ("stroke_profile_actions.json", "set_stroke_profile_scales_each_line_by_its_own_width"),
    ("symbol_delete_actions.json", "delete_symbol_orphan_confirm_ok_deletes_the_master_and_keeps_the_instance"),
}


class StoreModel:
    """Adapter exposing ``StateStore._held_model()`` as the host Model for
    ``Controller`` and the panel subscriptions, rendering every write back into
    ``store._document`` exactly as ``StateStore.apply_op`` does."""

    def __init__(self, store: StateStore) -> None:
        object.__setattr__(self, "_store", store)

    def _sync_back(self, model) -> None:
        store = object.__getattribute__(self, "_store")
        new = json.loads(document_to_test_json(model.document))
        if isinstance(store._document, dict):
            for k, v in store._document.items():
                if k not in new:
                    new[k] = v
        store._document = new
        store._model_view = json.dumps(new, sort_keys=True)

    @property
    def document(self):
        return object.__getattribute__(self, "_store")._held_model().document

    def edit_document(self, doc) -> None:
        model = object.__getattribute__(self, "_store")._held_model()
        model.edit_document(doc)
        self._sync_back(model)

    def set_document_unbracketed(self, doc) -> None:
        model = object.__getattribute__(self, "_store")._held_model()
        model.set_document_unbracketed(doc)
        self._sync_back(model)

    def __getattr__(self, name: str):
        return getattr(object.__getattribute__(self, "_store")._held_model(), name)

    def __setattr__(self, name: str, value) -> None:
        if name == "_store":
            object.__setattr__(self, name, value)
        else:
            setattr(object.__getattribute__(self, "_store")._held_model(), name, value)


class _CounterRng:
    def __init__(self, draw) -> None:
        self._draw = draw

    def choices(self, alphabet, k: int = 1):
        n = len(alphabet)
        return [alphabet[self._draw() % n] for _ in range(k)]


def _sync_selection_colors(store: StateStore) -> None:
    """Update ``store._state['fill_color']`` / ``'stroke_color'`` directly from
    a uniform selection without firing ``subscribe_active_color``."""
    if store._document is None:
        return
    doc = test_json_to_document(json.dumps(store._document))
    if not doc.selection:
        return
    elems = []
    for es in doc.selection:
        try:
            elems.append(doc.get_element(es.path))
        except Exception:
            continue
    if not elems:
        return
    fills = [
        ("#" + f.color.to_hex() if f is not None else None)
        for f in (element_fill(e) for e in elems)
    ]
    if len(set(fills)) == 1:
        store._state["fill_color"] = fills[0]
    strokes = [
        ("#" + s.color.to_hex() if s is not None else None)
        for s in (element_stroke(e) for e in elems)
    ]
    if len(set(strokes)) == 1:
        store._state["stroke_color"] = strokes[0]


def _run_case(fixture_name: str, tc: dict) -> tuple[str, list[str]]:
    """Run one action-corpus case.

    Returns ``("UNKNOWN", unknown_verbs)``, ``("EQUAL", [])``, or
    ``("DIFFERS", [])``. Raises on undeclared action or runtime error.
    """
    case_name = tc["name"]

    # 1. Load setup SVG and apply optional document selection in case order.
    svg_text = (SVG_DIR / tc["setup_svg"]).read_text(encoding="utf-8")
    doc = svg_to_document(svg_text)
    if tc.get("selection") is not None:
        doc = dataclasses.replace(
            doc,
            selection=Selection.of(
                [ElementSelection.all(tuple(p)) for p in tc["selection"]]
            ),
        )

    # 2. Initialize StateStore with global + panel defaults and keep the
    # default artboards minted for files that declare none.
    store = StateStore(
        defaults=state_defaults(W["state"]),
        document=json.loads(document_to_test_json(doc)),
    )
    for pid, spec in W["panels"].items():
        store.init_panel(pid, panel_state_defaults(spec))
    default_artboards = copy.deepcopy(store._document.get("artboards"))

    # 2b. Host launch wiring: Stroke, active-colour, and Properties subscriptions.
    ctrl = Controller(StoreModel(store))
    subscribe_stroke_panel(store, lambda: ctrl)
    subscribe_active_color(store, lambda: ctrl)
    subscribe_properties_panel(store, lambda: ctrl.model)

    # 3. Optional Layers-panel selection.
    if tc.get("layers_panel_selection") is not None:
        store.set_panel(
            "layers",
            "layers_panel_selection",
            [{"__path__": list(p)} for p in tc["layers_panel_selection"]],
        )
        store.set_active_panel("layers")

    # 4. Deterministic id source shared by artboard.py and StateStore.
    counter = 0

    def draw() -> int:
        nonlocal counter
        v = counter
        counter += 1
        return v

    set_test_id_rng(draw)
    store._artboard_id_rng = _CounterRng(draw)

    diagnostics: list = []
    try:
        # 5. Dispatch each action step.
        for step in tc["actions"]:
            action_name = step["action"]
            if action_name not in W["actions"]:
                raise AssertionError(
                    f"{fixture_name}/{case_name}: undeclared action {action_name!r}"
                )
            action_spec = W["actions"][action_name]
            cat = action_spec.get("category")
            if isinstance(cat, str) and cat and panel_content_id(cat) in W["panels"]:
                store.set_active_panel(cat)
            _sync_selection_colors(store)

            params = dict(step.get("params") or {})
            for pname, pdef in (action_spec.get("params") or {}).items():
                if pname not in params and isinstance(pdef, dict) and "default" in pdef:
                    params[pname] = pdef["default"]

            run_effects(
                copy.deepcopy(action_spec.get("effects") or []),
                {"param": params},
                store,
                actions=W["actions"],
                dialogs=W["dialogs"],
                diagnostics=diagnostics,
            )
    finally:
        set_test_id_rng(None)

    unknown_verbs = [
        x["key"] for x in diagnostics if x.get("reason") == "unknown_effect"
    ]
    if unknown_verbs:
        return ("UNKNOWN", unknown_verbs)

    # 6. Compare resulting document against the golden.
    golden_text = (ACTIONS_DIR / tc["expected_json"]).read_text(encoding="utf-8")
    golden_obj = json.loads(golden_text)
    doc_after = copy.deepcopy(store._document)
    if (
        "artboards" not in golden_obj
        and doc_after.get("artboards") == default_artboards
    ):
        doc_after.pop("artboards", None)

    actual_text = document_to_test_json(
        test_json_to_document(json.dumps(doc_after))
    ).strip()
    if actual_text == golden_text.strip():
        return ("EQUAL", [])
    return ("DIFFERS", [])


def test_action_fixture_population():
    on_disk = sorted(
        p.name
        for p in ACTIONS_DIR.glob("*.json")
        if not p.name.endswith("_expected.json")
    )
    assert ACTION_FIXTURES == on_disk, (
        f"ACTION_FIXTURES out of sync with test_fixtures/actions/: "
        f"missing={sorted(set(on_disk) - set(ACTION_FIXTURES))}, "
        f"extra={sorted(set(ACTION_FIXTURES) - set(on_disk))}"
    )
    assert len(ACTION_FIXTURES) >= 37, f"expected >= 37 files, got {len(ACTION_FIXTURES)}"


def test_action_corpus_against_reference():
    shipped = json.loads(SHIPPED_VERBS_PATH.read_text(encoding="utf-8"))
    declared_not_run = set(shipped["not_run"]["reference"])

    all_pairs: set[tuple[str, str]] = set()
    equal_pairs: set[tuple[str, str]] = set()
    unknown_pairs: set[tuple[str, str]] = set()
    differs_pairs: set[tuple[str, str]] = set()
    unknown_verbs_seen: set[str] = set()
    total_cases = 0

    for fixture_name in ACTION_FIXTURES:
        cases = json.loads((ACTIONS_DIR / fixture_name).read_text(encoding="utf-8"))
        assert isinstance(cases, list) and len(cases) > 0, (
            f"{fixture_name} must be a non-empty JSON list"
        )
        for tc in cases:
            total_cases += 1
            case_name = tc["name"]
            pair = (fixture_name, case_name)
            assert pair not in all_pairs, f"duplicate case {pair}"
            all_pairs.add(pair)
            try:
                outcome, verbs = _run_case(fixture_name, tc)
            except AssertionError:
                raise
            except Exception as exc:
                raise AssertionError(
                    f"EXCEPTION in {fixture_name}/{case_name}: {exc!r}"
                ) from exc

            if outcome == "UNKNOWN":
                undeclared = sorted(set(verbs) - declared_not_run)
                assert not undeclared, (
                    f"{fixture_name}/{case_name}: unknown_effect verbs not in "
                    f"not_run.reference: {undeclared}"
                )
                unknown_verbs_seen.update(verbs)
                unknown_pairs.add(pair)
            elif outcome == "EQUAL":
                equal_pairs.add(pair)
            else:
                differs_pairs.add(pair)

    assert total_cases >= 233, f"expected >= 233 cases, got {total_cases}"
    print(
        f"action corpus: {total_cases} cases; "
        f"{len(equal_pairs)} EQUAL, {len(unknown_pairs)} UNKNOWN "
        f"({len(unknown_verbs_seen)} verbs), {len(differs_pairs)} DIFFERS"
    )

    nonexistent = sorted(REFERENCE_DIFFERS - all_pairs)
    stale_equal = sorted(REFERENCE_DIFFERS & equal_pairs)
    stale_unknown = sorted(REFERENCE_DIFFERS & unknown_pairs)
    unlisted = sorted(differs_pairs - REFERENCE_DIFFERS)

    assert not nonexistent, f"REFERENCE_DIFFERS names nonexistent cases: {nonexistent}"
    assert not stale_equal, f"REFERENCE_DIFFERS has stale EQUAL cases (remove them): {stale_equal}"
    assert not stale_unknown, f"REFERENCE_DIFFERS has stale UNKNOWN cases (remove them): {stale_unknown}"
    assert not unlisted, (
        f"unlisted DIFFERS cases ({len(unlisted)}): {unlisted}"
    )


if __name__ == "__main__":
    test_action_fixture_population()
    test_action_corpus_against_reference()
    print("PASS test_action_corpus")
