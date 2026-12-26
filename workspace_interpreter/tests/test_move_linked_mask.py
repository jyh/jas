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


def test_polyline_control_point_count_and_positions():
    from geometry.element import Polyline, control_point_count, control_points
    pts5 = ((0.0, 0.0), (10.0, 7.0), (20.0, 0.0), (30.0, 7.0), (40.0, 0.0))
    pl5 = Polyline(points=pts5)
    assert control_point_count(pl5) == 5
    assert control_points(pl5) == list(pts5)

    pts3 = ((1.0, 2.0), (5.0, 9.0), (12.0, 3.0))
    pl3 = Polyline(points=pts3)
    assert control_point_count(pl3) == 3
    assert control_points(pl3) == list(pts3)


def test_text_partial_single_anchor_moves_linked_mask():
    from document.document import ElementSelection
    from geometry.element import Fill, Mask, Rect, RgbColor, Text, move_control_points
    white = Fill(color=RgbColor(1.0, 1.0, 1.0, 1.0), opacity=1.0)
    mask = Mask(subtree=Rect(x=5.0, y=5.0, width=20.0, height=20.0, fill=white), clip=True, linked=True)
    t = Text(x=10.0, y=20.0, content="hi", mask=mask)
    moved = move_control_points(t, ElementSelection.partial((0, 0), {0}).kind, 12.0, -4.0)
    assert moved.x == 22.0 and moved.y == 16.0
    assert moved.mask is not None and moved.mask.subtree.x == 17.0 and moved.mask.subtree.y == 1.0
