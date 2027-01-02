"""Shared action corpus (``test_fixtures/actions/*.json``) against the Python
reference interpreter.

Runs every case in ``ACTION_FIXTURES`` (all non-``*_expected.json`` files under
``test_fixtures/actions/``) through ``workspace_interpreter.effects.run_effects``
with launch defaults, host subscriptions (Stroke, active-colour, Properties),
dispatch-time panel activation, selection-aware colour reads, deterministic id
minting, and per-action batch commits on the store's held Model, then classifies
every case into exactly one of four outcomes:

- EXCEPTION: fails the test immediately naming the case.
- UNKNOWN: at least one ``unknown_effect`` diagnostic was recorded; every
  named verb must appear in ``not_run.reference`` of
  ``test_fixtures/unknown_effect/shipped_verbs.json``, every such
  ``(file, case_name)`` pair must be listed in ``REFERENCE_UNKNOWN`` (a
  two-sided check: unlisted UNKNOWN cases and stale entries — EQUAL, DIFFERS,
  or nonexistent — both fail), and the case is not compared further.
- EQUAL: no unknown effect and the post-action document equals the golden.
  Every EQUAL case is then checked against its optional non-document oracles:
  ``expected_dialog`` (open dialog ``id``, plus ``params`` and ``state`` as
  subsets, where ``state`` is ``eval_context()["dialog"]`` including derived
  ``get:`` keys), ``expected_panel_scope`` (per-panel subset of
  ``get_panel_state(panel_id)``), ``expected_panel_state`` (subset of
  ``eval_context()["state"]``), ``expected_view`` (exact float comparison of
  ``zoom_level`` / ``view_offset_x`` / ``view_offset_y`` on the held Model),
  ``expected_can_undo``, ``expected_can_redo`` and ``expected_undo_steps``
  (from the store's held Model). Every mismatch must be
  listed in ``REFERENCE_ORACLE_DIFFERS`` as ``(file, case_name, key)`` (a
  two-sided check: unlisted mismatches, listed entries that now match,
  nonexistent cases, and entries whose case is not EQUAL all fail).
- DIFFERS: no unknown effect and the post-action document differs from the
  golden; every such ``(file, case_name)`` pair must be listed in
  ``REFERENCE_DIFFERS`` (a two-sided check: unlisted diffs and stale entries
  both fail). DIFFERS cases are not compared on the non-document oracles
  (their document outcome already names them).

Oracles NOT compared here:
- ``expected_layout``: every case carrying it is UNKNOWN, and the reference
  interpreter has no layout model.

Known limits of this gate:
1. Some EQUAL cases still read EQUAL when their ``actions`` list is emptied
   (dialog openers, panel-state writes, view actions, round-trip toggles, and
   no-ops). The test counts them in its summary line (along with how many also
   carry ``expected_dialog``, ``expected_panel_scope``,
   ``expected_panel_state``, or ``expected_view``, all of which this gate
   compares except entries listed in ``REFERENCE_ORACLE_DIFFERS``) and asserts
   every one carries ``expected_can_undo`` and ``expected_can_redo``. For those
   with no dialog, panel or view oracle, EQUAL plus ``expected_can_undo`` /
   ``expected_can_redo`` asserts only the post-action document and whether an
   undo/redo step was recorded, not intermediate states.
2. A listed ``REFERENCE_DIFFERS`` case (or a listed
   ``REFERENCE_ORACLE_DIFFERS`` key) is not guarded at all (any further change
   to its output is invisible until the divergence is resolved and the entry
   removed).
3. Step 6's round trip through ``test_json_to_document`` /
   ``document_to_test_json`` drops keys ``test_json_to_document`` does not
   know, so a field the reference writes under a wrong name reads EQUAL.
"""

from __future__ import annotations

import copy
import dataclasses
import json
import pathlib
import sys

import pytest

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
    "outline_stroke_actions.json",
    "panel_scope_actions.json",
    "place_concept_instance.json",
    "place_instance.json",
    "promote_concept_actions.json",
    "state_actions.json",
    "stroke_actions.json",
    "stroke_profile_actions.json",
    "symbol_delete_actions.json",
    "symbols_panel_actions.json",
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

# Known cases whose actions hit an unimplemented effect in the reference
# interpreter (every named verb must appear in not_run.reference of
# test_fixtures/unknown_effect/shipped_verbs.json). Two-sided check: any
# unlisted UNKNOWN case fails, and any listed pair that becomes EQUAL,
# DIFFERS, or nonexistent fails as stale.
REFERENCE_UNKNOWN: set[tuple[str, str]] = {
    ("artboard_actions.json", "convert_to_artboards_makes_one_of_each_element"),
    ("artboard_actions.json", "convert_to_artboards_of_nothing_is_no_step"),
    ("outline_stroke_actions.json", "outline_stroke_and_back"),
    ("outline_stroke_actions.json", "outline_stroke_of_a_box"),
    ("outline_stroke_actions.json", "outline_stroke_of_a_text_does_nothing"),
    ("outline_stroke_actions.json", "outline_stroke_of_an_instance"),
    ("outline_stroke_actions.json", "outline_stroke_of_arrows"),
    ("window_actions.json", "toggle_canvas_maximize_maximizes_the_canvas"),
    ("window_actions.json", "toggle_pane_hides_the_toolbar"),
    ("window_actions.json", "toggle_pane_twice_shows_the_dock_again"),
    ("window_actions.json", "toggle_panel_hides_an_on_screen_panel"),
    ("window_actions.json", "toggle_panel_raises_a_background_tab"),
    ("window_actions.json", "toggle_panel_shows_a_panel_in_no_group"),
}

# Known divergences between the reference interpreter and Rust's action-corpus
# goldens, each to be adjudicated separately (either side may be wrong:
# POLICY.md section 3 makes the reference the golden unless the spec says
# otherwise). Two-sided check: any unlisted DIFFERS fails, and any listed pair
# that becomes EQUAL, UNKNOWN, or nonexistent fails as stale.
#
# The six of boolean.json: by BOOLEAN.md the curves stay, a shape that Divide
# does not change stays the element it is, and the pieces stand in the order of
# the shapes they came from. The reference's arm (boolean_law.py) makes corners
# of curves, as the apps did until 2026-12.
REFERENCE_DIFFERS: set[tuple[str, str]] = {
    ("boolean.json", "boolean_divide_a_masked_rect_in_two"),
    ("boolean.json", "boolean_divide_inside_a_group_keeps_the_place_of_its_first_operand"),
    ("boolean.json", "boolean_divide_one_bar_turned"),
    ("boolean.json", "boolean_divide_overlapping_rects"),
    ("boolean.json", "boolean_merge_leaves_a_circle_in_front_as_it_is"),
    ("boolean.json", "boolean_trim_leaves_a_circle_in_front_as_it_is"),
}

# Known non-document oracle divergences on EQUAL cases, keyed by
# (fixture_name, case_name, oracle_key) where oracle_key is one of
# expected_dialog, expected_panel_scope, expected_panel_state, expected_view,
# expected_can_undo, expected_can_redo, expected_undo_steps. Two-sided check: any unlisted
# mismatch fails, and any listed entry that matches, names a nonexistent
# case, or names a case that is not EQUAL fails as stale.
REFERENCE_ORACLE_DIFFERS: set[tuple[str, str, str]] = {
    # The reference keeps the row selection as it is: that the rows follow
    # their elements (LAYERS.md) is the apps' own work.
    ("layer_actions.json", "delete_hidden_layers_takes_the_layers_whose_eye_is_closed",
     "expected_panel_scope"),
}

_COMPARED_ORACLE_KEYS = (
    "expected_dialog",
    "expected_panel_scope",
    "expected_panel_state",
    "expected_view",
    "expected_can_undo",
    "expected_can_redo",
    "expected_undo_steps",
)

_DIALOG_OR_PANEL_ORACLE_KEYS = (
    "expected_dialog",
    "expected_panel_scope",
    "expected_panel_state",
    "expected_view",
)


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
    from document.controller import (
        FillSummaryUniform, StrokeSummaryUniform,
        selection_fill_summary, selection_stroke_summary,
    )
    fs = selection_fill_summary(doc)
    if isinstance(fs, FillSummaryUniform):
        store._state["fill_color"] = (
            "#" + fs.fill.color.to_hex() if fs.fill is not None else None
        )
    ss = selection_stroke_summary(doc)
    if isinstance(ss, StrokeSummaryUniform):
        store._state["stroke_color"] = (
            "#" + ss.stroke.color.to_hex() if ss.stroke is not None else None
        )


def _json_value_eq(a, b) -> bool:
    """JSON equality with one number type, keeping booleans apart from numbers.

    Matches Rust's ``json_value_eq``: ``45 == 45.0``, while ``True != 1`` and
    ``False != 0``.
    """
    if isinstance(a, bool) or isinstance(b, bool):
        return isinstance(a, bool) and isinstance(b, bool) and a is b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return float(a) == float(b)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(_json_value_eq(x, y) for x, y in zip(a, b))
    if isinstance(a, dict) and isinstance(b, dict):
        return len(a) == len(b) and all(
            k in b and _json_value_eq(v, b[k]) for k, v in a.items()
        )
    return type(a) is type(b) and a == b


def _check_subset(actual: dict, expected: dict, label: str) -> str | None:
    """Assert every key in ``expected`` is PRESENT in ``actual`` with an equal
    JSON value (absent is never null). Returns a reason string on mismatch."""
    for key, want in expected.items():
        if key not in actual:
            return f"{label} missing key {key!r} (expected {want!r})"
        got = actual[key]
        if not _json_value_eq(got, want):
            return f"{label}.{key} is {got!r}, expected {want!r}"
    return None


def _compare_oracles(tc: dict, store: StateStore) -> dict[str, str]:
    """Compare an EQUAL case's optional non-document oracles against ``store``.

    Compares ``expected_dialog``, ``expected_panel_scope``,
    ``expected_panel_state``, ``expected_view``, ``expected_can_undo``, and
    ``expected_can_redo``.
    Returns ``{oracle_key: mismatch_reason}`` for each mismatching key.
    """
    mismatches: dict[str, str] = {}

    if "expected_dialog" in tc:
        exp = tc["expected_dialog"]
        assert isinstance(exp, dict), f"expected_dialog must be a dict, got {exp!r}"
        actual_id = store.get_dialog_id()
        if actual_id is None:
            mismatches["expected_dialog"] = (
                f"no dialog open, expected {exp.get('id')!r}"
            )
        elif not _json_value_eq(actual_id, exp["id"]):
            mismatches["expected_dialog"] = (
                f"dialog id is {actual_id!r}, expected {exp['id']!r}"
            )
        else:
            msg = None
            if "params" in exp:
                assert isinstance(exp["params"], dict)
                actual_params = store.get_dialog_params()
                if actual_params is None:
                    actual_params = {}
                msg = _check_subset(actual_params, exp["params"], "dialog.params")
            if msg is None and "state" in exp:
                assert isinstance(exp["state"], dict)
                actual_state = store.eval_context().get("dialog")
                if actual_state is None:
                    actual_state = {}
                msg = _check_subset(actual_state, exp["state"], "dialog.state")
            if msg is not None:
                mismatches["expected_dialog"] = msg

    if "expected_panel_scope" in tc:
        exp = tc["expected_panel_scope"]
        assert isinstance(exp, dict), f"expected_panel_scope must be a dict, got {exp!r}"
        for panel_id, want_map in exp.items():
            assert isinstance(want_map, dict)
            actual_scope = store.get_panel_state(panel_id)
            msg = _check_subset(actual_scope, want_map, f"panel[{panel_id!r}]")
            if msg is not None:
                mismatches["expected_panel_scope"] = msg
                break

    if "expected_panel_state" in tc:
        exp = tc["expected_panel_state"]
        assert isinstance(exp, dict), f"expected_panel_state must be a dict, got {exp!r}"
        actual_state = store.eval_context()["state"]
        msg = _check_subset(actual_state, exp, "state")
        if msg is not None:
            mismatches["expected_panel_state"] = msg

    if "expected_view" in tc:
        exp = tc["expected_view"]
        assert isinstance(exp, dict), f"expected_view must be a dict, got {exp!r}"
        model = store._held_model()
        for key, want in exp.items():
            assert key in ("zoom_level", "view_offset_x", "view_offset_y"), (
                f"expected_view names unknown view field {key!r}"
            )
            assert isinstance(want, (int, float)) and not isinstance(want, bool), (
                f"expected_view.{key} must be a number, got {want!r}"
            )
            got = getattr(model, key)
            if got != float(want):
                mismatches["expected_view"] = (
                    f"view.{key} is {got!r}, expected {float(want)!r}"
                )
                break

    if "expected_can_undo" in tc or "expected_can_redo" in tc:
        model = store._held_model()
        if "expected_can_undo" in tc:
            want = tc["expected_can_undo"]
            assert isinstance(want, bool), (
                f"expected_can_undo must be a bool, got {want!r}"
            )
            got = model.can_undo
            if not _json_value_eq(got, want):
                mismatches["expected_can_undo"] = (
                    f"can_undo is {got!r}, expected {want!r}"
                )
        if "expected_can_redo" in tc:
            want = tc["expected_can_redo"]
            assert isinstance(want, bool), (
                f"expected_can_redo must be a bool, got {want!r}"
            )
            got = model.can_redo
            if not _json_value_eq(got, want):
                mismatches["expected_can_redo"] = (
                    f"can_redo is {got!r}, expected {want!r}"
                )

    if "expected_undo_steps" in tc:  # last, for counting undoes them
        model = store._held_model()
        steps = 0
        while model.can_undo:
            model.undo()
            steps += 1
        if steps != tc["expected_undo_steps"]:
            mismatches["expected_undo_steps"] = (
                f"{steps} undo steps, expected {tc['expected_undo_steps']}"
            )

    return mismatches


def _check_reference_unknown(
    declared: set[tuple[str, str]],
    unknown_pairs: set[tuple[str, str]],
    all_pairs: set[tuple[str, str]],
    equal_pairs: set[tuple[str, str]],
    differs_pairs: set[tuple[str, str]],
) -> None:
    """Two-sided check for ``REFERENCE_UNKNOWN``."""
    nonexistent = sorted(declared - all_pairs)
    stale_equal = sorted(declared & equal_pairs)
    stale_differs = sorted(declared & differs_pairs)
    unlisted = sorted(unknown_pairs - declared)

    assert not nonexistent, (
        f"REFERENCE_UNKNOWN has stale nonexistent cases (remove them): {nonexistent}"
    )
    assert not stale_equal, (
        f"REFERENCE_UNKNOWN has stale EQUAL cases (remove them): {stale_equal}"
    )
    assert not stale_differs, (
        f"REFERENCE_UNKNOWN has stale DIFFERS cases (remove them): {stale_differs}"
    )
    assert not unlisted, (
        f"unlisted UNKNOWN cases ({len(unlisted)}): {unlisted}"
    )


def _check_oracle_differs(
    declared: set[tuple[str, str, str]],
    oracle_differs: dict[tuple[str, str, str], str],
    all_pairs: set[tuple[str, str]],
    equal_pairs: set[tuple[str, str]],
) -> None:
    """Two-sided check for ``REFERENCE_ORACLE_DIFFERS``."""
    invalid_keys = sorted(t for t in declared if t[2] not in _COMPARED_ORACLE_KEYS)
    nonexistent = sorted(t for t in declared if (t[0], t[1]) not in all_pairs)
    not_equal = sorted(
        t for t in declared if (t[0], t[1]) in all_pairs and (t[0], t[1]) not in equal_pairs
    )
    stale_matching = sorted(
        t
        for t in declared
        if t[2] in _COMPARED_ORACLE_KEYS
        and (t[0], t[1]) in equal_pairs
        and t not in oracle_differs
    )
    unlisted = sorted(set(oracle_differs) - declared)

    assert not invalid_keys, (
        f"REFERENCE_ORACLE_DIFFERS names uncompared oracle keys: {invalid_keys}"
    )
    assert not nonexistent, (
        f"REFERENCE_ORACLE_DIFFERS names nonexistent cases: {nonexistent}"
    )
    assert not not_equal, (
        f"REFERENCE_ORACLE_DIFFERS names non-EQUAL cases (remove them): {not_equal}"
    )
    assert not stale_matching, (
        f"REFERENCE_ORACLE_DIFFERS has stale entries that match (remove them): {stale_matching}"
    )
    assert not unlisted, (
        f"unlisted oracle DIFFERS ({len(unlisted)}): "
        + "; ".join(f"{t}: {oracle_differs[t]}" for t in unlisted)
    )


def _run_case(
    fixture_name: str,
    tc: dict,
    goldens_dir: pathlib.Path = ACTIONS_DIR,
) -> tuple[str, list[str], StateStore]:
    """Run one action-corpus case.

    Returns ``("UNKNOWN", unknown_verbs, store)``, ``("EQUAL", [], store)``, or
    ``("DIFFERS", [], store)``. Raises on undeclared action or runtime error.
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
    if tc.get("panel_state") is not None:
        panel_state = tc["panel_state"]
        assert isinstance(panel_state, dict), (
            f"{fixture_name}/{case_name}: panel_state must be a dict, got {panel_state!r}"
        )
        for pid, kvs in panel_state.items():
            assert isinstance(pid, str) and panel_content_id(pid) in W["panels"], (
                f"{fixture_name}/{case_name}: unknown panel_state panel {pid!r}"
            )
            assert isinstance(kvs, dict), (
                f"{fixture_name}/{case_name}: panel_state[{pid!r}] must be a dict, got {kvs!r}"
            )
            declared = panel_state_defaults(W["panels"][panel_content_id(pid)])
            for k, v in kvs.items():
                assert k in declared, (
                    f"{fixture_name}/{case_name}: panel_state[{pid!r}] names {k!r}, which the panel does not declare"
                )
                store.set_panel(pid, k, v)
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

    # Build the held Model once before the first action so a YAML write in
    # step 5 enters as an undoable step against the setup document.
    model = store._held_model()
    if isinstance(tc.get("view"), dict):
        for key, val in tc["view"].items():
            setattr(model, key, float(val))

    diagnostics: list = []
    try:
        # 5. Dispatch each action step, ending each action's batch as a host
        # does so YAML writes sync as one step and no-op transactions drop.
        for step in tc["actions"]:
            action_name = step["action"]
            if action_name not in W["actions"]:
                raise AssertionError(
                    f"{fixture_name}/{case_name}: undeclared action {action_name!r}"
                )
            action_spec = W["actions"][action_name]
            case_panel = tc.get("panel")
            if case_panel is not None:
                assert (
                    isinstance(case_panel, str)
                    and panel_content_id(case_panel) in W["panels"]
                ), f"{fixture_name}/{case_name}: unknown panel {case_panel!r}"
                store.set_active_panel(case_panel)
            else:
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
            if store._document is not None:
                store._held_model().commit_txn()
                _sync_selection_colors(store)
    finally:
        set_test_id_rng(None)

    unknown_verbs = [
        x["key"] for x in diagnostics if x.get("reason") == "unknown_effect"
    ]
    if unknown_verbs:
        return ("UNKNOWN", unknown_verbs, store)

    # 6. Compare resulting document against the golden.
    golden_text = (goldens_dir / tc["expected_json"]).read_text(encoding="utf-8")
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
        return ("EQUAL", [], store)
    return ("DIFFERS", [], store)


def _run_case_naming_it(
    fixture_name: str, tc: dict, how: str = ""
) -> tuple[str, list[str], StateStore]:
    """Run ``_run_case`` and wrap any non-assertion exception with the case name."""
    try:
        return _run_case(fixture_name, tc)
    except AssertionError:
        raise
    except Exception as exc:
        raise AssertionError(
            f"EXCEPTION in {fixture_name}/{tc['name']}{how}: {exc!r}"
        ) from exc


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


def test_json_value_eq_and_oracle_guards():
    # Numbers compare by value; booleans never compare equal to numbers.
    assert _json_value_eq(45, 45.0)
    assert _json_value_eq({"a": [1, 2.5]}, {"a": [1.0, 2.5]})
    assert not _json_value_eq(True, 1)
    assert not _json_value_eq(True, 1.0)
    assert not _json_value_eq(False, 0)
    assert not _json_value_eq(False, 0.0)
    assert not _json_value_eq([True], [1])
    assert not _json_value_eq({"k": False}, {"k": 0})
    assert _json_value_eq(True, True)
    assert _json_value_eq(None, None)
    assert not _json_value_eq(None, False)
    assert not _json_value_eq(45, 45.5)
    assert not _json_value_eq({"a": 1}, {"a": 1, "b": 2})

    # Subset check: a key must be PRESENT for a null expectation to pass.
    assert _check_subset({"x": None}, {"x": None}, "scope") is None
    assert _check_subset({}, {"x": None}, "scope") is not None
    assert _check_subset({"x": 1}, {"x": True}, "scope") is not None
    assert _check_subset({"x": 45}, {"x": 45.0}, "scope") is None

    # Dialog state comparison reads eval_context()["dialog"] (including
    # derived get: properties) and rejects absent keys for null.
    s = StateStore(defaults={"flag": False, "count": 1})
    s.init_panel("p", {"sel": [{"__path__": [0, 1]}], "opt": None})
    s.init_dialog(
        "d",
        defaults={"v": 45, "empty": None},
        params={"mode": "edit"},
        props={"derived": {"get": "v + 1"}},
    )
    assert _compare_oracles(
        {
            "expected_dialog": {
                "id": "d",
                "params": {"mode": "edit"},
                "state": {"v": 45.0, "empty": None, "derived": 46.0},
            },
            "expected_panel_scope": {"p": {"sel": [{"__path__": [0, 1]}], "opt": None}},
            "expected_panel_state": {"flag": False, "count": 1.0},
        },
        s,
    ) == {}
    # Absent key for null fails, and bool-for-number fails.
    assert "expected_dialog" in _compare_oracles(
        {"expected_dialog": {"id": "d", "state": {"missing": None}}}, s
    )
    assert "expected_panel_state" in _compare_oracles(
        {"expected_panel_state": {"count": True}}, s
    )
    assert "expected_panel_scope" in _compare_oracles(
        {"expected_panel_scope": {"p": {"missing": None}}}, s
    )

    # Two-sided REFERENCE_ORACLE_DIFFERS guard rejects non-EQUAL, nonexistent,
    # stale matching, and unlisted mismatches.
    all_p = {("f.json", "eq"), ("f.json", "unk"), ("f.json", "dif")}
    eq_p = {("f.json", "eq")}
    _check_oracle_differs(
        {("f.json", "eq", "expected_dialog")},
        {("f.json", "eq", "expected_dialog"): "mismatch"},
        all_p,
        eq_p,
    )
    for bad_declared, bad_actual, expected_frag in [
        ({("f.json", "eq", "expected_layout")}, {}, "uncompared"),
        ({("f.json", "missing", "expected_dialog")}, {}, "nonexistent"),
        ({("f.json", "unk", "expected_dialog")}, {}, "non-EQUAL"),
        ({("f.json", "dif", "expected_dialog")}, {}, "non-EQUAL"),
        ({("f.json", "eq", "expected_dialog")}, {}, "stale"),
        (set(), {("f.json", "eq", "expected_dialog"): "bad"}, "unlisted"),
    ]:
        try:
            _check_oracle_differs(bad_declared, bad_actual, all_p, eq_p)
        except AssertionError as exc:
            assert expected_frag in str(exc), f"unexpected error: {exc}"
        else:
            raise AssertionError(f"expected AssertionError containing {expected_frag!r}")


def test_reference_unknown_guard():
    """Two-sided REFERENCE_UNKNOWN guard rejects nonexistent, stale EQUAL,
    stale DIFFERS, and unlisted UNKNOWN cases, naming the offending pairs."""
    all_p = {("f.json", "eq"), ("f.json", "unk"), ("f.json", "dif")}
    eq_p = {("f.json", "eq")}
    unk_p = {("f.json", "unk")}
    dif_p = {("f.json", "dif")}

    _check_reference_unknown({("f.json", "unk")}, unk_p, all_p, eq_p, dif_p)

    for bad_declared, bad_unknown, expected_frags in [
        (
            {("f.json", "unk"), ("f.json", "missing")},
            unk_p,
            ("stale", "nonexistent", "('f.json', 'missing')"),
        ),
        (
            {("f.json", "unk"), ("f.json", "eq")},
            unk_p,
            ("stale", "EQUAL", "('f.json', 'eq')"),
        ),
        (
            {("f.json", "unk"), ("f.json", "dif")},
            unk_p,
            ("stale", "DIFFERS", "('f.json', 'dif')"),
        ),
        (
            set(),
            unk_p,
            ("unlisted", "UNKNOWN", "('f.json', 'unk')"),
        ),
    ]:
        try:
            _check_reference_unknown(bad_declared, bad_unknown, all_p, eq_p, dif_p)
        except AssertionError as exc:
            msg = str(exc)
            for frag in expected_frags:
                assert frag in msg, f"expected {frag!r} in error: {msg}"
        else:
            raise AssertionError(f"expected AssertionError matching {expected_frags!r}")


def test_case_named_panel_overrides_action_category():
    """A case naming ``panel`` activates THAT panel rather than its action's
    ``category`` panel; a case without ``panel`` keeps the category fallback."""
    base = {
        "name": "named_panel_probe",
        "setup_svg": "rect_with_stroke.svg",
        "actions": [
            {
                "action": "open_swatch_options",
                "params": {"mode": "create", "color": "#ff0000"},
            }
        ],
        "expected_json": "open_swatch_options_create_expected.json",
    }
    assert W["actions"]["open_swatch_options"]["category"] == "swatches"

    # Naming a panel OTHER than the action's category (`swatches`) activates
    # the named panel (`brushes_panel_content`), whose `selected_library` is
    # `default_brushes` rather than Swatches' `web_colors`.
    for panel_spelling in ("brushes_panel_content", "brushes"):
        tc = dict(base, panel=panel_spelling)
        outcome, verbs, store = _run_case("inline", tc)
        assert outcome == "EQUAL" and not verbs, (outcome, verbs)
        assert store.get_active_panel_id() == "brushes_panel_content", (
            f"panel={panel_spelling!r}: active panel is {store.get_active_panel_id()!r}, "
            f"expected 'brushes_panel_content'"
        )
        assert store.get_dialog_params()["library"] == "default_brushes", (
            f"panel={panel_spelling!r}: dialog library is {store.get_dialog_params()['library']!r}, "
            f"expected 'default_brushes'"
        )

    # Without `panel`, the runner still activates the action's category panel.
    outcome, verbs, store = _run_case("inline", base)
    assert outcome == "EQUAL" and not verbs, (outcome, verbs)
    assert store.get_active_panel_id() == "swatches_panel_content"
    assert store.get_dialog_params()["library"] == "web_colors"


def test_action_corpus_against_reference():
    shipped = json.loads(SHIPPED_VERBS_PATH.read_text(encoding="utf-8"))
    declared_not_run = set(shipped["not_run"]["reference"])

    all_pairs: set[tuple[str, str]] = set()
    equal_pairs: set[tuple[str, str]] = set()
    unknown_pairs: set[tuple[str, str]] = set()
    differs_pairs: set[tuple[str, str]] = set()
    unknown_verbs_seen: set[str] = set()
    oracle_differs: dict[tuple[str, str, str], str] = {}
    no_actions_equal: dict[tuple[str, str], dict] = {}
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
            outcome, verbs, store = _run_case_naming_it(fixture_name, tc)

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
                for key, reason in _compare_oracles(tc, store).items():
                    oracle_differs[(fixture_name, case_name, key)] = reason
                no_actions_outcome, _, _ = _run_case_naming_it(
                    fixture_name, dict(tc, actions=[]), how=" with its actions removed"
                )
                if no_actions_outcome == "EQUAL":
                    no_actions_equal[pair] = tc
            else:
                differs_pairs.add(pair)

    assert total_cases >= 233, f"expected >= 233 cases, got {total_cases}"
    no_actions_with_dialog_or_panel = sum(
        1
        for tc in no_actions_equal.values()
        if any(k in tc for k in _DIALOG_OR_PANEL_ORACLE_KEYS)
    )
    print(
        f"action corpus: {total_cases} cases; "
        f"{len(equal_pairs)} EQUAL, {len(unknown_pairs)} UNKNOWN "
        f"({len(unknown_verbs_seen)} verbs), {len(differs_pairs)} DIFFERS; "
        f"{len(oracle_differs)} oracle DIFFERS; "
        f"{len(no_actions_equal)} of {len(equal_pairs)} EQUAL cases read EQUAL "
        f"with their actions removed ({no_actions_with_dialog_or_panel} with a "
        f"dialog, panel or view oracle)"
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

    _check_reference_unknown(
        REFERENCE_UNKNOWN, unknown_pairs, all_pairs, equal_pairs, differs_pairs
    )
    _check_oracle_differs(REFERENCE_ORACLE_DIFFERS, oracle_differs, all_pairs, equal_pairs)

    missing_undo_redo = sorted(
        pair
        for pair, tc in no_actions_equal.items()
        if "expected_can_undo" not in tc or "expected_can_redo" not in tc
    )
    assert not missing_undo_redo, (
        "EQUAL cases that still read EQUAL with actions removed must carry "
        f"both expected_can_undo and expected_can_redo: {missing_undo_redo}"
    )
    assert no_actions_equal, (
        "no EQUAL case read EQUAL with its actions removed (empty-actions rerun is broken)"
    )
    assert len(no_actions_equal) < len(equal_pairs), (
        "every EQUAL case read EQUAL with its actions removed (actions were not removed)"
    )


@pytest.mark.parametrize("raising_run", [1, 2])
def test_exception_in_either_run_names_the_case(monkeypatch, raising_run):
    """An exception in either run of an action-corpus case is wrapped in an
    AssertionError naming ``<fixture>/<case>`` (and noting the empty-actions
    rerun on the second call), chained from the original exception."""
    real_run_case = _run_case
    counts: dict[tuple[str, str], int] = {}
    planted_pairs: list[tuple[str, str]] = []
    planted = RuntimeError("planted")

    def stub(fixture_name: str, tc: dict):
        pair = (fixture_name, tc["name"])
        counts[pair] = counts.get(pair, 0) + 1
        if counts[pair] == raising_run:
            planted_pairs.append(pair)
            raise planted
        return real_run_case(fixture_name, tc)

    monkeypatch.setattr(sys.modules[__name__], "_run_case", stub)

    with pytest.raises(AssertionError) as exc_info:
        test_action_corpus_against_reference()

    assert len(planted_pairs) == 1, f"expected 1 planted pair, got {planted_pairs}"
    fixture_name, case_name = planted_pairs[0]
    msg = str(exc_info.value)
    assert f"{fixture_name}/{case_name}" in msg, (
        f"expected {fixture_name}/{case_name!r} in {msg!r}"
    )
    assert ("with its actions removed" in msg) is (raising_run == 2), (
        f"raising_run={raising_run}: unexpected message {msg!r}"
    )
    assert exc_info.value.__cause__ is planted


if __name__ == "__main__":
    test_action_fixture_population()
    test_json_value_eq_and_oracle_guards()
    test_reference_unknown_guard()
    test_case_named_panel_overrides_action_category()
    test_action_corpus_against_reference()
    print("PASS test_action_corpus")
