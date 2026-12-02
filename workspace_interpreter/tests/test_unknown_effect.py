"""THE REFERENCE NAMES AN EFFECT IT DOES NOT RUN (STATUS-jas row 380).

Row 378's bare-verb gate found the reference had NO `doc.delete_selection`
arm: both orphan confirms' OK closed the dialog having deleted nothing, and
nothing had noticed, because `_run_one` FELL THROUGH and returned None for a
key it has no arm for. Only Rust's engine reported one (`UnknownEffect`).

Now the fall-through appends `{"level": "warning", "key": <verb>, "reason":
"unknown_effect"}` to the batch's diagnostics. The census below drives every
one-key verb the schema declares and requires the set the reference does not
run to equal NOT_RUN, a declaration with a reason per verb, both ways: a new
silent verb reds, and so does a declared one the reference now runs.
"""

import json
import pathlib

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORKSPACE = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))


def _unknown(effects: list) -> list[str]:
    diagnostics: list = []
    run_effects(effects, {}, StateStore(), actions=WORKSPACE["actions"],
                dialogs=WORKSPACE["dialogs"], diagnostics=diagnostics)
    return [d["key"] for d in diagnostics if d.get("reason") == "unknown_effect"]


def test_an_effect_the_reference_does_not_run_is_named():
    assert _unknown([{"doc.planted_verb": None}]) == ["doc.planted_verb"]


def test_an_effect_the_reference_runs_is_not_named():
    """CONTROL: a verb with an arm (row 378's) reads clean."""
    assert _unknown([{"doc.copy_selection_to_clipboard": None}]) == []


def test_the_as_binding_is_not_the_verb():
    """`as:` rides beside a verb; the diagnostic names the verb, never `as`."""
    assert _unknown([{"doc.planted_verb": None, "as": "x"}]) == ["doc.planted_verb"]


# ── the census: every verb the SHIPPED workspace uses ─────────────────────
#
# The population is the shipped one: each one-key verb an effect list in
# `workspace/workspace.json` uses, driven with its FIRST shipped argument (a
# null argument reads an arm guarded on its argument's shape, `foreach` or
# `layout`, as unknown). What the reference does not run is declared below by
# family, each with its reason. LIMIT: one argument per verb; a verb whose arm
# runs some arguments and not others is read by its first.

_HOST_LAYOUT = "the pane and dock layout is the host's (each port's layout runtime); the interpreter holds none"
_HOST_VIEW = "the viewport (zoom, fit) is the host's; the interpreter holds none"
_HOST_APPEARANCE = "the app's appearance (its theme) is the host's"
_HOST_FILE = "the file save is the host's (Rust's engine names it for its shell; Swift's PdfExport seam)"
_ALGORITHM = ("geometry with no live Python implementation (transcripts/REFERENCE_CENSUS.md: align, "
              "boolean and the transforms are frozen_only); a caller supplies it through platform_effects")
_PARAGRAPH = ("the paragraph-apply law has no live Python implementation: the ports' paragraph_host "
              "runs it, and test_fixtures/paragraph_apply is read by Rust and Swift only (row 383)")
_BRUSH_CONFIRM = ("the brush-options confirm (a per-mode dispatch over the brush library) has no live "
                  "Python implementation; the only Python is the frozen app's platform effect, "
                  "jas/tools/yaml_tool_effects.py (row 383)")

NOT_RUN = {
    **{v: _HOST_LAYOUT for v in (
        "layout", "load_layout", "save_layout", "delete_layout", "revert_layout", "reset_layout",
        "tile", "maximize", "restore", "close_panel", "show_panel", "create_child", "remove_child")},
    **{v: _HOST_VIEW for v in (
        "doc.zoom.apply", "doc.zoom.fit_all_artboards", "doc.zoom.fit_elements", "doc.zoom.fit_rect",
        "doc.zoom.set")},
    **{v: _HOST_APPEARANCE for v in ("save_appearance", "switch_appearance")},
    "geometry.export_pdf": _HOST_FILE,
    **{v: _ALGORITHM for v in (
        "align_bottom", "align_horizontal_center", "align_left", "align_right", "align_top",
        "align_vertical_center", "distribute_bottom", "distribute_horizontal_center",
        "distribute_horizontal_spacing", "distribute_left", "distribute_right", "distribute_top",
        "distribute_vertical_center", "distribute_vertical_spacing",
        "boolean_crop", "boolean_divide", "boolean_exclude", "boolean_exclude_compound",
        "boolean_intersection", "boolean_intersection_compound", "boolean_merge",
        "boolean_subtract_back", "boolean_subtract_front", "boolean_subtract_front_compound",
        "boolean_trim", "boolean_union", "boolean_union_compound", "make_compound_shape",
        "release_compound_shape", "expand_compound_shape", "repeat_boolean_operation",
        "doc.rotate.apply", "doc.scale.apply", "doc.shear.apply", "doc.preview.clear",
        "doc.preview.restore", "doc.translate_selection", "release_transform")},
    "toggle_paragraph_field": _PARAGRAPH,
    "reset_paragraph_panel": _PARAGRAPH,
    "brush.options_confirm": _BRUSH_CONFIRM,
}


def _schema_one_key_verbs() -> set[str]:
    schema = json.loads((ROOT / "schema" / "action.schema.json").read_text(encoding="utf-8"))
    obj = [b for b in schema["$defs"]["effect"]["oneOf"] if b.get("type") == "object"]
    assert len(obj) == 1
    return set(obj[0]["properties"])


def _shipped_first_args() -> dict:
    """verb -> its first shipped argument, over every effect list in the
    compiled workspace (an effect is a one-key object, `as:` aside, sitting
    in a list)."""
    verbs = _schema_one_key_verbs()
    first: dict = {}

    def walk(x, in_list: bool):
        if isinstance(x, dict):
            keys = [k for k in x if k != "as"]
            if in_list and len(keys) == 1 and keys[0] in verbs:
                first.setdefault(keys[0], x[keys[0]])
            for v in x.values():
                walk(v, False)
        elif isinstance(x, list):
            for v in x:
                walk(v, True)

    walk(WORKSPACE, False)
    return first


def test_the_census_reads_the_shipped_population():
    """CONTROL: the walk finds the shipped one-key verbs (133 of the schema's
    136 at row 380), the commonest among them. A BARE verb (`- doc.revert`) is
    a string, not a one-key object, so it is not in this population: row 378's
    bare-verb law covers it (its one-key form must act in every runner)."""
    first = _shipped_first_args()
    assert len(first) >= 120, len(first)
    assert {"doc.op", "open_dialog", "set", "dispatch"} <= set(first)


def test_every_shipped_verb_the_reference_does_not_run_is_declared_and_no_declaration_is_stale():
    from workspace_interpreter.state_store import _op_layer_on_path
    _op_layer_on_path()
    unrun = set()
    for verb, arg in sorted(_shipped_first_args().items()):
        if verb in _unknown_of(verb, arg):
            unrun.add(verb)
    silent = sorted(unrun - set(NOT_RUN))
    stale = sorted(set(NOT_RUN) - unrun)
    assert not silent, f"shipped verbs the reference does not run, undeclared: {silent}"
    assert not stale, f"declared not-run, but the reference runs them now: drop the rows: {stale}"


def _unknown_of(verb, arg) -> list[str]:
    return _unknown([{verb: arg}])


def test_reset_boolean_panel_forgets_the_last_operation():
    """Row 383: the Boolean panel's Reset Panel clears what Repeat replays
    (`state.last_boolean_op`), as Rust's engine does. Until row 383 the
    reference had no arm; the shipped action's own `set` after it hid that."""
    store = StateStore()
    store.set("last_boolean_op", "union")
    d: list = []
    run_effects([{"reset_boolean_panel": True}], {}, store, diagnostics=d)
    assert store.get("last_boolean_op") is None
    assert [x for x in d if x.get("reason") == "unknown_effect"] == []
