"""THE BARE-VERB LAW, in the reference (STATUS-jas row 378).

The schema closes the set of bare-string effects (`schema/action.schema.json`,
`$defs.effect`). In every runner a bare verb V does exactly what its one-key
form `{V: null}` does, and the one-key form does something on the case's setup
unless the runner declares V a no-op for itself, with a reason. The shared
corpus `test_fixtures/bare_verbs/bare_verbs.json` holds one setup per verb; the
engine, the web runner and Swift read it too.

Row 376 is the defect this exists for: the web runner's bare branch returned
having done nothing for every bare verb it did not name, while the one-key
arms below it worked. A check that an ARM EXISTS for each verb reads green
under that defect, because the arms were there; only running the bare form
and the one-key form side by side sees it.

The verb list is DERIVED from the schema, never from the corpus: a verb added
to the schema without a case here fails by name.
"""

import copy
import json
import pathlib

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "test_fixtures"
SCHEMA = json.loads((ROOT / "schema" / "action.schema.json").read_text(encoding="utf-8"))
CORPUS = json.loads((ROOT / "test_fixtures" / "bare_verbs" / "bare_verbs.json").read_text(encoding="utf-8"))
WORKSPACE = json.loads((ROOT / "workspace" / "workspace.json").read_text(encoding="utf-8"))
ACTIONS = WORKSPACE["actions"]
DIALOGS = WORKSPACE["dialogs"]
PORT = "reference"


def schema_bare_verbs() -> list[str]:
    """The string enum of `$defs.effect`: the bare verbs the schema declares."""
    enums = [b["enum"] for b in SCHEMA["$defs"]["effect"]["oneOf"]
             if b.get("type") == "string"]
    assert len(enums) == 1, f"one string branch in $defs.effect, found {len(enums)}"
    return list(enums[0])


def _opened(name: str) -> dict:
    _op_layer_on_path()
    from geometry.svg import svg_to_document
    from geometry.test_json import document_to_test_json
    text = (FIXTURES / "svg" / name).read_text(encoding="utf-8")
    return json.loads(document_to_test_json(svg_to_document(text)))


def _run(store: StateStore, effects: list) -> None:
    run_effects(effects, {}, store, actions=ACTIONS, dialogs=DIALOGS)


def _prepared(case: dict, opened: dict, saved: dict | None) -> StateStore:
    """A fresh store on a COPY of the one decode: an open mints artboard ids,
    so three separate opens would differ before any verb ran."""
    store = StateStore(document=copy.deepcopy(opened))
    if saved is not None:
        store.hold_saved_document(copy.deepcopy(saved))
    if case["setup"]:
        _run(store, copy.deepcopy(case["setup"]))
    return store


def _fingerprint(store: StateStore) -> dict:
    """Everything a bare verb can touch in the reference: the document (its
    selection included), the undo checkpoints, the dialog and its preview
    snapshot, the copy record, the two window requests, and global state."""
    doc = copy.deepcopy(store._document)
    # The store mints an artboard id for a file that declares none, fresh per
    # store; the id is not a bare verb's business, so it reads positionally.
    for i, board in enumerate((doc or {}).get("artboards") or []):
        if isinstance(board, dict) and "id" in board:
            board["id"] = f"<artboard {i}>"
    return {
        "document": json.dumps(doc, sort_keys=True, default=str),
        "snapshots": len(store.snapshots()),
        "dialog_id": store.get_dialog_id(),
        "dialog_snapshot": store.has_dialog_snapshot(),
        "copied_paths": repr(getattr(store, "copied_paths", None)),
        "pending_close_window": store.pending_close_window,
        "pending_save_all_then_close": store.pending_save_all_then_close,
        "state": json.dumps(store._state, sort_keys=True, default=str),
    }


def _outcomes(case: dict) -> tuple[dict, dict, dict]:
    """(nothing, one-key, bare): three fresh stores on the setup; the subject
    batch runs nothing, `{V: null}`, or `V`, each followed by `then`."""
    then = case.get("then", [])
    verb = case["verb"]
    opened = _opened(case["setup_svg"])
    saved = _opened(case["host_saved_svg"]) if "host_saved_svg" in case else None
    out = []
    for subject in ([], [{verb: None}], [verb]):
        store = _prepared(case, opened, saved)
        batch = subject + copy.deepcopy(then)
        if batch:
            _run(store, batch)
        out.append(_fingerprint(store))
    return out[0], out[1], out[2]


def _case(verb: str) -> dict:
    return next(c for c in CORPUS["cases"] if c["verb"] == verb)


# ── the corpus against the schema ────────────────────────────────────


def test_the_schema_declares_bare_verbs():
    """CONTROL: the derivation reads a non-empty list (8 at row 378)."""
    assert len(schema_bare_verbs()) >= 8, schema_bare_verbs()


def test_every_schema_verb_has_exactly_one_case_and_no_case_is_foreign():
    verbs = schema_bare_verbs()
    cased = [c["verb"] for c in CORPUS["cases"]]
    dupes = sorted({v for v in cased if cased.count(v) > 1})
    assert not dupes, f"duplicate cases: {dupes}"
    missing = sorted(set(verbs) - set(cased))
    foreign = sorted(set(cased) - set(verbs))
    assert not missing, f"schema bare verbs with no case in bare_verbs.json: {missing}"
    assert not foreign, f"cases for verbs the schema does not declare bare: {foreign}"


def test_every_setup_is_one_key_effects_only():
    """The setup cannot depend on the branch under test: no bare string, no
    dispatch (which would pull in an action's YAML)."""
    for c in CORPUS["cases"]:
        for eff in c["setup"] + c.get("then", []):
            assert isinstance(eff, dict) and len(eff) == 1, (c["verb"], eff)
            assert "dispatch" not in eff, (c["verb"], eff)


def test_no_op_declarations_name_known_ports_with_a_reason():
    ports = set(CORPUS["ports"])
    for c in CORPUS["cases"]:
        for port, why in c["no_op"].items():
            assert port in ports, (c["verb"], port)
            assert isinstance(why, str) and why.strip(), (c["verb"], port)


# ── the law ──────────────────────────────────────────────────────────


@pytest.mark.parametrize("verb", schema_bare_verbs())
def test_a_bare_verb_does_what_its_one_key_form_does(verb):
    case = _case(verb)
    nothing, keyed, bare = _outcomes(case)
    assert bare == keyed, (
        f"bare `{verb}` and `{{{verb}: null}}` leave different states: "
        f"{ {k: (bare[k], keyed[k]) for k in keyed if bare[k] != keyed[k]} }")
    if PORT in case["no_op"]:
        assert keyed == nothing, f"`{verb}` is declared a no-op here and changed state"
    else:
        assert keyed != nothing, (
            f"`{{{verb}: null}}` changed nothing on its setup, so the law above "
            f"is vacuous for it: fix the setup, or declare a no-op with a reason")
