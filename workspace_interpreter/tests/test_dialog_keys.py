"""What a key does while a dialog is open (test_fixtures/dialog_keys/), run
against the reference. Rust and Swift run the same file."""

import json
import os
from pathlib import Path

import pytest

from workspace_interpreter.dialog_keys import dialog_key, primary_buttons
from workspace_interpreter.loader import load_workspace

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS = Path(REPO_ROOT, "test_fixtures", "dialog_keys", "dialog_key_answers.json")


@pytest.fixture(scope="module")
def ws():
    return load_workspace(os.path.join(REPO_ROOT, "workspace"))


def _cases():
    return json.loads(CORPUS.read_text(encoding="utf-8"))["cases"]


def test_the_corpus_holds_every_answer():
    acts = [(c["expected"] or {}).get("act") for c in _cases()]
    assert min(acts.count("dismiss"), acts.count("press"), acts.count(None)) >= 5, acts


@pytest.mark.parametrize("case", _cases(), ids=lambda c: c["name"])
def test_dialog_key(ws, case):
    dialog = case["dialog_spec"] if "dialog_spec" in case else ws["dialogs"][case["dialog"]]
    assert dialog_key(dialog, case["chord"], case["ctx"]) == case["expected"]


def test_every_modal_dialog_has_one_default_button_and_no_flyout_has_one(ws):
    """Enter presses THE primary button, so a second one, or one with no id,
    would leave Enter to the order of a map."""
    modal = {k: v for k, v in ws["dialogs"].items() if v["modal"]}
    assert len(modal) >= 25 and len(modal) < len(ws["dialogs"]), len(modal)
    for name, spec in ws["dialogs"].items():
        ids = [b.get("id") for b in primary_buttons(spec["content"])]
        assert (len(ids) == 1 and ids[0]) if spec["modal"] else ids == [], (name, ids)
