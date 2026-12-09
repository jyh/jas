"""Shared model-verbs corpus (``test_fixtures/dialog_actions/model_verbs.json``)
against the Python reference interpreter.

Runs every case in ``test_fixtures/dialog_actions/model_verbs.json`` through
``test_action_corpus._run_case`` against its sibling goldens directory. Every
step must be a plain action step (``{"action"}`` or ``{"action", "params"}``:
this runner drives no dialog), the post-action document must read ``EQUAL``,
every case must carry ``expected_can_undo``, and all non-document oracles
checked by ``_compare_oracles`` must match.
"""

from __future__ import annotations

import json
import pathlib

import pytest

from workspace_interpreter.tests.test_action_corpus import (
    _compare_oracles,
    _run_case,
)

ROOT = pathlib.Path(__file__).resolve().parents[2]
DIALOG_ACTIONS_DIR = ROOT / "test_fixtures" / "dialog_actions"
MODEL_VERBS_PATH = DIALOG_ACTIONS_DIR / "model_verbs.json"
_CASES: list[dict] = json.loads(MODEL_VERBS_PATH.read_text(encoding="utf-8"))


def test_model_verbs_corpus_population():
    assert len(_CASES) >= 12, f"expected >= 12 cases, got {len(_CASES)}"
    names = [tc["name"] for tc in _CASES]
    assert len(names) == len(set(names)), f"duplicate case names: {names}"


@pytest.mark.parametrize("tc", _CASES, ids=[tc["name"] for tc in _CASES])
def test_model_verbs_case(tc):
    case_name = tc["name"]
    for step in tc["actions"]:
        assert isinstance(step, dict) and set(step) in (
            {"action"},
            {"action", "params"},
        ), (
            f"{case_name}: unsupported step kind (this runner drives no dialog): "
            f"{step!r}"
        )

    outcome, unknown_verbs, store = _run_case(
        "dialog_actions/model_verbs.json", tc, DIALOG_ACTIONS_DIR
    )
    assert outcome == "EQUAL", (
        f"{case_name}: expected EQUAL, got {outcome} "
        f"(unknown_verbs={unknown_verbs})"
    )
    assert "expected_can_undo" in tc, f"{case_name}: missing expected_can_undo"
    mismatches = _compare_oracles(tc, store)
    assert not mismatches, f"{case_name}: oracle mismatches: {mismatches}"
