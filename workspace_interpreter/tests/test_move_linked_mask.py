"""Cross-language fixture runner for Item 309: linked mask moves with its
element on whole-element moves, while unlinked masks, partial anchor drags,
and elements that move by transform keep their mask subtree unchanged."""
from __future__ import annotations

import json
import os
import sys

import pytest

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
if os.path.join(_ROOT, "jas") not in sys.path:
    sys.path.insert(0, os.path.join(_ROOT, "jas"))

from document.model import Model
from document.op_apply import op_apply
from geometry.test_json import document_to_test_json, test_json_to_document

_FIXTURE = os.path.join(_ROOT, "test_fixtures", "algorithms", "move_linked_mask.json")


def _load_cases():
    with open(_FIXTURE, encoding="utf-8") as f:
        return json.load(f)["cases"]


@pytest.mark.parametrize("case", _load_cases(), ids=lambda c: c["name"])
def test_move_linked_mask_case(case):
    doc = test_json_to_document(json.dumps(case["doc"]))
    model = Model()
    model.set_document_unbracketed(doc)
    model.begin_txn()
    op_apply(model, case["op"])
    model.commit_txn()

    want = document_to_test_json(test_json_to_document(json.dumps(case["expected"])))
    got = document_to_test_json(model.document)
    assert got == want, f"{case['name']}:\ngot:  {got}\nwant: {want}"
