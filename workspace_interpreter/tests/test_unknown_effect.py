"""THE REFERENCE NAMES AN EFFECT IT DOES NOT RUN (STATUS-jas row 380).

Row 378's bare-verb gate found the reference had NO `doc.delete_selection`
arm: both orphan confirms' OK closed the dialog having deleted nothing, and
nothing had noticed, because `_run_one` FELL THROUGH and returned None for a
key it has no arm for. Only Rust's engine reported one (`UnknownEffect`).

Now the fall-through appends `{"level": "warning", "key": <verb>, "reason":
"unknown_effect"}` to the batch's diagnostics. The census below drives every
one-key verb the shipped workspace uses and requires the set the reference
does not run to equal its declaration, both ways: a new silent verb reds, and
so does a declared one the reference now runs.

Row 381 gave the census to the two active ports, and row 385 to the engine.
The population and every runner's declaration live in ONE shared fixture,
`test_fixtures/unknown_effect/shipped_verbs.json`, so the four not-run sets
read side by side. The population is pinned there because "the first shipped
argument" is an ORDER: Python reads the workspace in file order, a Rust
`serde_json` map is sorted and a Swift dictionary has none, so three walks
would drive three different arguments. This file owns the population: its
freshness test reds when the shipped workspace moves, and

    python -m workspace_interpreter.tests.test_unknown_effect --write

rewrites `verbs` (and nothing else) from the walk below.
"""

import json
import pathlib
import sys

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORKSPACE = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))
FIXTURE_PATH = ROOT / "test_fixtures" / "unknown_effect" / "shipped_verbs.json"
PORT = "reference"


def _fixture() -> dict:
    return json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))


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


# ── the population: every verb the SHIPPED workspace uses ─────────────────
#
# Each one-key verb an effect list in `workspace/workspace.json` uses, with its
# FIRST shipped argument (a null argument reads an arm guarded on its
# argument's shape, `foreach` or `layout`, as unknown). LIMIT: one argument per
# verb; a verb whose arm runs some arguments and not others is read by its
# first.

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
    return dict(sorted(first.items()))


def test_the_census_reads_the_shipped_population():
    """CONTROL: the walk finds the shipped one-key verbs (133 of the schema's
    136 at row 380), the commonest among them. A BARE verb (`- doc.revert`) is
    a string, not a one-key object, so it is not in this population: row 378's
    bare-verb law covers it (its one-key form must act in every runner)."""
    first = _shipped_first_args()
    assert len(first) >= 120, len(first)
    assert {"doc.op", "open_dialog", "set", "dispatch"} <= set(first)


def test_the_shared_population_is_the_shipped_one():
    """The fixture's `verbs` is this walk's, argument for argument, so Rust and
    Swift drive what the reference drives. Stale after a workspace change:
    run this module with `--write`."""
    pinned = _fixture()["verbs"]
    walked = _shipped_first_args()
    added = sorted(set(walked) - set(pinned))
    gone = sorted(set(pinned) - set(walked))
    moved = sorted(v for v in set(walked) & set(pinned) if walked[v] != pinned[v])
    assert not (added or gone or moved), (
        f"shipped_verbs.json is stale (added {added}, gone {gone}, argument moved {moved}): "
        "python -m workspace_interpreter.tests.test_unknown_effect --write")


def test_every_declaration_names_a_family_with_a_reason():
    fx = _fixture()
    families = fx["families"]
    assert all(isinstance(r, str) and r.strip() for r in families.values()), families
    assert set(fx["not_run"]) == set(fx["ports"]), (fx["ports"], sorted(fx["not_run"]))
    for port, declared in fx["not_run"].items():
        unknown_verb = sorted(set(declared) - set(fx["verbs"]))
        unknown_family = sorted({f for f in declared.values() if f not in families})
        assert not unknown_verb, f"{port} declares verbs outside the population: {unknown_verb}"
        assert not unknown_family, f"{port} names families the fixture does not hold: {unknown_family}"
    used = {f for declared in fx["not_run"].values() for f in declared.values()}
    assert not sorted(set(families) - used), f"families no port uses: {sorted(set(families) - used)}"


def test_every_shipped_verb_the_reference_does_not_run_is_declared_and_no_declaration_is_stale():
    from workspace_interpreter.state_store import _op_layer_on_path
    _op_layer_on_path()
    fx = _fixture()
    unrun = {verb for verb, arg in fx["verbs"].items() if verb in _unknown([{verb: arg}])}
    declared = set(fx["not_run"][PORT])
    silent = sorted(unrun - declared)
    stale = sorted(declared - unrun)
    assert not silent, f"shipped verbs the reference does not run, undeclared: {silent}"
    assert not stale, f"declared not-run, but the reference runs them now: drop the rows: {stale}"


def test_every_schema_effect_key_is_used_by_the_shipped_workspace():
    """Every effect key declared in `schema/action.schema.json` has a user in
    the shipped workspace (`workspace/workspace.json`); an orphaned key with no
    user fails by name (row 803)."""
    props = _schema_one_key_verbs()
    seen: set[str] = set()

    def walk(x, in_list: bool) -> None:
        if isinstance(x, dict):
            if in_list and x and set(x).issubset(props | {"in"}):
                for k in x:
                    if k in props:
                        seen.add(k)
            for v in x.values():
                walk(v, False)
        elif isinstance(x, list):
            for v in x:
                walk(v, True)

    walk(WORKSPACE, False)
    unused = sorted(props - seen)
    assert not unused, (
        f"schema/action.schema.json declares effect keys no shipped workspace uses: {unused}")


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


def _write_population() -> None:
    fx = _fixture()
    fx["verbs"] = _shipped_first_args()
    FIXTURE_PATH.write_text(json.dumps(fx, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="")
    print(f"wrote {len(fx['verbs'])} verbs to {FIXTURE_PATH.relative_to(ROOT)}")


if __name__ == "__main__":
    if sys.argv[1:] != ["--write"]:
        sys.exit("usage: python -m workspace_interpreter.tests.test_unknown_effect --write")
    _write_population()
