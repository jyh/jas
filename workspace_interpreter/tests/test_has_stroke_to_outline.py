"""`active_document.selection_has_stroke_to_outline` (STROKES.md, Outline
Stroke), against the shared fixture the apps read too."""

import json
import pathlib

import pytest

from workspace_interpreter.state_store import StateStore, _op_layer_on_path

_op_layer_on_path()

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

FIXTURES = pathlib.Path(__file__).resolve().parents[2] / "test_fixtures"
DATA = json.loads((FIXTURES / "algorithms" / "has_stroke_to_outline.json").read_text(encoding="utf-8"))


@pytest.mark.parametrize("case", DATA["cases"], ids=lambda c: str(c["selection"]))
def test_has_stroke_to_outline(case):
    doc = json.loads(document_to_test_json(svg_to_document((FIXTURES / "svg" / DATA["svg"]).read_text(encoding="utf-8"))))
    doc["selection"] = [{"kind": "all", "path": p} for p in case["selection"]]
    assert StateStore(document=doc).eval_context()["active_document"]["selection_has_stroke_to_outline"] is case["has"]
